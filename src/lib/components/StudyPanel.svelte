<script lang="ts">
  // Local AI step 4: review flashcards (spaced repetition) and take quizzes.
  // Big text, big buttons, keyboard shortcuts (Space / 1 / 2, A–D).
  import { onMount, onDestroy } from "svelte";
  import { decks, studyOpen, updateDeck, dueCards, grade, mastery, scoreText, BOX_DAYS, type StudyCard } from "../stores/study";

  const deck = $derived($studyOpen ? $decks.find((d) => d.id === $studyOpen!.deckId) ?? null : null);
  const mode = $derived($studyOpen?.mode ?? "cards");

  // ---- flashcards ----
  let queue = $state<StudyCard[]>([]);
  let flipped = $state(false);
  let reviewed = $state(0);
  let started = $state("");

  // ---- quiz ----
  let qi = $state(0);
  let chosen = $state<number | null>(null);
  let right = $state(0);
  let wrong = $state<number[]>([]);
  let finished = $state(false);

  $effect(() => {
    const key = $studyOpen ? `${$studyOpen.deckId}:${$studyOpen.mode}` : "";
    if (key && key !== started && deck) {
      started = key;
      queue = dueCards(deck.cards, Date.now());
      flipped = false;
      reviewed = 0;
      qi = 0;
      chosen = null;
      right = 0;
      wrong = [];
      finished = false;
    }
    if (!key) started = "";
  });

  function close() {
    studyOpen.set(null);
  }
  function reviewAll() {
    if (deck) queue = [...deck.cards].sort((a, b) => a.box - b.box);
    flipped = false;
  }
  async function answer(remembered: boolean) {
    const c = queue[0];
    if (!c || !deck) return;
    const g = grade(c, remembered, Date.now());
    await updateDeck(deck.id, (d) => ({ ...d, cards: d.cards.map((x) => (x.front === c.front ? g : x)) }));
    reviewed++;
    // Forgotten cards come back at the end of today's queue.
    queue = remembered ? queue.slice(1) : [...queue.slice(1), g];
    flipped = false;
  }
  const nextDue = $derived(deck && deck.cards.length ? Math.min(...deck.cards.map((c) => c.due)) : 0);

  function pick(k: number) {
    if (!deck || chosen !== null) return;
    chosen = k;
    if (k === deck.quiz[qi].answer) right++;
    else wrong = [...wrong, qi + 1];
  }
  function nextQ() {
    if (!deck) return;
    if (qi + 1 >= deck.quiz.length) finished = true;
    else {
      qi++;
      chosen = null;
    }
  }
  function restartQuiz() {
    qi = 0;
    chosen = null;
    right = 0;
    wrong = [];
    finished = false;
  }

  function onKey(e: KeyboardEvent) {
    if (!$studyOpen || !deck) return;
    if (e.key === "Escape") return close();
    if (mode === "cards" && queue.length) {
      if (e.key === " ") {
        e.preventDefault();
        flipped = !flipped;
      } else if (flipped && e.key === "1") void answer(false);
      else if (flipped && e.key === "2") void answer(true);
    } else if (mode === "quiz" && !finished) {
      const k = "abcd".indexOf(e.key.toLowerCase());
      const n = "1234".indexOf(e.key);
      if (chosen === null && (k >= 0 || n >= 0)) pick(k >= 0 ? k : n);
      else if (chosen !== null && (e.key === "Enter" || e.key === " ")) {
        e.preventDefault();
        nextQ();
      }
    }
  }
  onMount(() => window.addEventListener("keydown", onKey));
  onDestroy(() => window.removeEventListener("keydown", onKey));
  const L = ["A", "B", "C", "D"];
  const dateVN = (t: number) => new Date(t).toLocaleDateString("vi-VN");
</script>

{#if $studyOpen && deck}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="back" onclick={close}>
    <div class="panel" role="dialog" aria-modal="true" aria-label="Ôn tập" tabindex="-1" onclick={(e) => e.stopPropagation()}>
      <div class="head">
        <div>
          <p class="eyebrow">{mode === "cards" ? "Thẻ ghi nhớ" : "Trắc nghiệm"}</p>
          <h2>{deck.title}</h2>
        </div>
        <button class="x" onclick={close} aria-label="Đóng">✕ Đóng</button>
      </div>

      {#if mode === "cards"}
        <div class="bar"><i style="width:{mastery(deck.cards)}%"></i></div>
        <p class="meta">Đã thuộc {mastery(deck.cards)}% · {deck.cards.length} thẻ · hôm nay đã ôn {reviewed}</p>
        {#if queue.length}
          <button class="card" class:flipped onclick={() => (flipped = !flipped)}>
            <span class="side">{flipped ? "Mặt sau" : "Mặt trước"} · còn {queue.length} thẻ</span>
            <span class="front">{queue[0].front}</span>
            {#if flipped}
              <span class="answer">{queue[0].back}</span>
              {#if queue[0].source}<span class="src">Nguồn: {queue[0].source}</span>{/if}
            {:else}
              <span class="hint">Nghĩ câu trả lời, rồi bấm để lật thẻ (phím cách)</span>
            {/if}
          </button>
          {#if flipped}
            <div class="row">
              <button class="big no" onclick={() => answer(false)}>😕 Chưa nhớ <small>(1)</small></button>
              <button class="big yes" onclick={() => answer(true)}>😊 Nhớ rồi <small>(2)</small></button>
            </div>
            <p class="meta">“Nhớ rồi” → hẹn ôn lại sau {BOX_DAYS[Math.min(4, queue[0].box)]} ngày. “Chưa nhớ” → ôn lại ngay hôm nay.</p>
          {/if}
        {:else}
          <div class="empty">
            <p class="big-t">🎉 Hôm nay đã ôn xong!</p>
            {#if nextDue}<p class="meta">Lần ôn tới: {dateVN(nextDue)}</p>{/if}
            <button class="big" onclick={reviewAll}>Ôn lại tất cả thẻ</button>
          </div>
        {/if}
      {:else if deck.quiz.length}
        {#if !finished}
          {@const q = deck.quiz[qi]}
          <p class="meta">Câu {qi + 1}/{deck.quiz.length} · đúng {right}</p>
          <p class="q">{q.question}</p>
          <div class="opts">
            {#each q.options as o, k (k)}
              <button
                class="opt"
                class:ok={chosen !== null && k === q.answer}
                class:bad={chosen === k && k !== q.answer}
                disabled={chosen !== null}
                onclick={() => pick(k)}
              ><b>{L[k]}.</b> {o}</button>
            {/each}
          </div>
          {#if chosen !== null}
            <div class="explain" class:good={chosen === q.answer}>
              <b>{chosen === q.answer ? "Đúng rồi!" : `Chưa đúng — đáp án là ${L[q.answer]}.`}</b>
              {#if q.explain}<span>{q.explain}</span>{/if}
              {#if q.source}<span class="src">Nguồn: {q.source}</span>{/if}
            </div>
            <button class="big" onclick={nextQ}>{qi + 1 >= deck.quiz.length ? "Xem kết quả" : "Câu tiếp theo →"}</button>
          {/if}
        {:else}
          <div class="empty">
            <p class="big-t">{scoreText(right, deck.quiz.length)}</p>
            {#if wrong.length}<p class="meta">Các câu sai: {wrong.join(", ")} — xem lại giải thích trong file Word đề + đáp án.</p>{/if}
            <button class="big" onclick={restartQuiz}>Làm lại</button>
          </div>
        {/if}
      {:else}
        <p class="meta">Bộ này chưa có câu hỏi trắc nghiệm.</p>
      {/if}
    </div>
  </div>
{/if}

<style>
  .back { position: fixed; inset: 0; z-index: 900; background: rgba(5, 8, 18, 0.6); display: flex; align-items: flex-start; justify-content: center; padding: 6vh 16px 16px; }
  .panel { width: min(760px, 100%); max-height: 88vh; overflow-y: auto; background: var(--panel); border: 1px solid var(--line-strong); border-radius: 20px; padding: 22px 24px; display: flex; flex-direction: column; gap: 14px; box-shadow: 0 24px 60px rgba(0, 0, 0, 0.5); }
  .head { display: flex; justify-content: space-between; align-items: flex-start; gap: 12px; }
  .eyebrow { margin: 0; font-size: 12.5px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.04em; color: var(--accent-ink); }
  h2 { margin: 4px 0 0; font-size: 20px; color: var(--ink); }
  .x { min-height: 38px; padding: 0 14px; border-radius: 10px; border: 1px solid var(--line-strong); background: var(--bg); color: var(--ink-soft); font-size: 14px; white-space: nowrap; }
  .bar { height: 8px; border-radius: 6px; background: var(--line); overflow: hidden; }
  .bar i { display: block; height: 100%; background: #3fb27f; }
  .meta { margin: 0; font-size: 14px; color: var(--ink-faint); line-height: 1.5; }
  .card { min-height: 260px; display: flex; flex-direction: column; gap: 16px; justify-content: center; align-items: center; text-align: center; padding: 28px; border-radius: 18px; border: 1px solid var(--line-strong); background: var(--bg); color: var(--ink); }
  .card.flipped { border-color: var(--accent); }
  .side { font-size: 12.5px; color: var(--ink-faint); }
  .front { font-size: 24px; font-weight: 700; line-height: 1.4; }
  .answer { font-size: 19px; line-height: 1.6; color: var(--ink); padding-top: 12px; border-top: 1px dashed var(--line-strong); width: 100%; }
  .hint { font-size: 14px; color: var(--ink-faint); }
  .src { font-size: 13px; color: var(--ink-faint); }
  .row { display: flex; gap: 12px; }
  .big { flex: 1; min-height: 54px; padding: 0 18px; border-radius: 14px; border: 1px solid var(--line-strong); background: var(--accent); color: #fff; font-size: 17px; font-weight: 700; }
  .big small { font-weight: 400; opacity: 0.75; }
  .big.no { background: var(--bg); color: var(--ink); }
  .big.yes { background: #2f9e6e; border-color: #2f9e6e; }
  .empty { display: flex; flex-direction: column; gap: 12px; align-items: center; padding: 30px 0; text-align: center; }
  .big-t { margin: 0; font-size: 21px; font-weight: 700; color: var(--ink); line-height: 1.5; }
  .q { margin: 0; font-size: 20px; font-weight: 700; color: var(--ink); line-height: 1.5; }
  .opts { display: flex; flex-direction: column; gap: 10px; }
  .opt { text-align: left; min-height: 52px; padding: 12px 16px; border-radius: 14px; border: 1px solid var(--line-strong); background: var(--bg); color: var(--ink); font-size: 16.5px; line-height: 1.45; }
  .opt:disabled { cursor: default; }
  .opt.ok { border-color: #2f9e6e; background: rgba(47, 158, 110, 0.18); }
  .opt.bad { border-color: #e5484d; background: rgba(229, 72, 77, 0.16); }
  .explain { display: flex; flex-direction: column; gap: 6px; padding: 14px 16px; border-radius: 14px; background: rgba(229, 72, 77, 0.1); font-size: 15.5px; line-height: 1.55; color: var(--ink); }
  .explain.good { background: rgba(47, 158, 110, 0.12); }
</style>
