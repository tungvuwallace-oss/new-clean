// Local AI step 4: study pack — flashcard decks (Leitner boxes) and quizzes,
// kept per workspace. Pure helpers are tested by npm run test:study.
import type { Card, QuizQ } from "../bridge";

export interface StudyCard extends Card {
  /** Leitner box 1..5 (1 = learn again today). */
  box: number;
  /** Next review time (ms). */
  due: number;
}

export interface Deck {
  id: string;
  sessionId: string;
  title: string;
  createdAt: number;
  cards: StudyCard[];
  quiz: QuizQ[];
}

/** Days until the next review for each box. */
export const BOX_DAYS = [0, 1, 3, 7, 16];
const DAY = 86_400_000;

export function newCards(cards: Card[], now: number): StudyCard[] {
  return cards.map((c) => ({ ...c, box: 1, due: now }));
}

/** "Nhớ rồi" moves a card up a box; "Chưa nhớ" sends it back to box 1. */
export function grade(c: StudyCard, remembered: boolean, now: number): StudyCard {
  const box = remembered ? Math.min(5, c.box + 1) : 1;
  return { ...c, box, due: now + BOX_DAYS[box - 1] * DAY };
}

export function dueCards(cards: StudyCard[], now: number): StudyCard[] {
  return cards.filter((c) => c.due <= now).sort((a, b) => a.box - b.box || a.due - b.due);
}

/** How well the deck is known, for a progress bar: share of cards in box ≥ 3. */
export function mastery(cards: StudyCard[]): number {
  return cards.length ? Math.round((cards.filter((c) => c.box >= 3).length / cards.length) * 100) : 0;
}

/** Quizlet / Anki import: one card per line, term TAB definition. */
export function quizletText(cards: Card[]): string {
  const clean = (s: string) => s.replace(/[\t\r\n]+/g, " ").trim();
  return cards.map((c) => `${clean(c.front)}\t${clean(c.back)}`).join("\n");
}

export function cardsToRows(cards: Card[]): string[][] {
  return [["Mặt trước", "Mặt sau", "Nguồn"], ...cards.map((c) => [c.front, c.back, c.source])];
}

const L = ["A", "B", "C", "D"];

/** Quiz as a Word-ready exam: questions first, answer key + explanations at the end. */
export function quizToMarkdown(qs: QuizQ[], title: string): string {
  const head = [`# ĐỀ ÔN TẬP TRẮC NGHIỆM`, `Học liệu: ${title}`, `Số câu: ${qs.length} — Thời gian gợi ý: ${Math.max(5, Math.round(qs.length * 1.5))} phút`, ""];
  const body = qs.flatMap((q, i) => [`**Câu ${i + 1}.** ${q.question}`, ...q.options.map((o, k) => `${L[k]}. ${o}`), ""]);
  const key = ["## ĐÁP ÁN VÀ GIẢI THÍCH", ...qs.map((q, i) => `- **Câu ${i + 1}: ${L[q.answer]}** — ${q.explain}${q.source ? ` (${q.source})` : ""}`)];
  return [...head, ...body, ...key].join("\n");
}

/** Score text in plain Vietnamese, on the 10-point scale schools use. */
export function scoreText(right: number, total: number): string {
  const ten = total ? Math.round((right / total) * 100) / 10 : 0;
  const verdict = ten >= 8 ? "Giỏi!" : ten >= 6.5 ? "Khá — ôn lại các câu sai nhé." : ten >= 5 ? "Đạt — nên ôn thêm." : "Chưa đạt — ôn lại thẻ ghi nhớ rồi làm lại.";
  return `Đúng ${right}/${total} câu — ${ten.toLocaleString("vi-VN")} điểm. ${verdict}`;
}

// ---- persistence (per workspace) ---------------------------------------------

import { writable, get } from "svelte/store";
import { load, type Store } from "@tauri-apps/plugin-store";

export const decks = writable<Deck[]>([]);
let store: Store | null = null;
let loaded = false;

async function ensure(): Promise<void> {
  if (loaded) return;
  loaded = true;
  try {
    store = await load("study.json", { autoSave: false });
    decks.set(((await store.get<Deck[]>("decks")) ?? []) as Deck[]);
  } catch {
    store = null;
  }
}

async function save(): Promise<void> {
  if (!store) return;
  try {
    await store.set("decks", get(decks));
    await store.save();
  } catch {
    /* in-memory only */
  }
}

export async function addDeck(d: Omit<Deck, "id" | "createdAt">): Promise<string> {
  await ensure();
  const id = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
  decks.update((all) => [...all, { ...d, id, createdAt: Date.now() }]);
  await save();
  return id;
}

export async function updateDeck(id: string, f: (d: Deck) => Deck): Promise<void> {
  await ensure();
  decks.update((all) => all.map((d) => (d.id === id ? f(d) : d)));
  await save();
}

export async function loadDecks(): Promise<void> {
  await ensure();
}

/** Which deck the study panel shows (null = closed) and in which mode. */
export const studyOpen = writable<{ deckId: string; mode: "cards" | "quiz" } | null>(null);
