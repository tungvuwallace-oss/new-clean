// Activity history + automatic sort rules (B4). Persisted in activity.json
// (separate from settings.json so the two stores never race on one file).
// Works in both Full and Lite: nothing here needs AI.
import { writable, get } from "svelte/store";
import { load, type Store } from "@tauri-apps/plugin-store";
import { autoSortFolder } from "../bridge";

export type ActivityKind = "trash" | "sort" | "undo" | "auto" | "tool";

export interface Activity {
  ts: number; // unix ms
  kind: ActivityKind;
  /** Folder the action was about (trash: the scanned folder). */
  folder: string;
  count: number;
  /** Bytes moved to the trash (trash only). */
  bytes?: number;
  /** Extra detail, e.g. failures. */
  note?: string;
}

export interface SortRule {
  id: number;
  folder: string;
  mode: "type" | "date";
  enabled: boolean;
  lastRun?: number; // unix ms
  lastCount?: number;
  lastError?: string;
}

const MAX_HISTORY = 200;
/** Only move files untouched for this long (lets downloads/edits finish). */
export const RULE_MIN_AGE_SECS = 10 * 60;
/** How often enabled rules run while the app is open. */
export const RULE_INTERVAL_MS = 15 * 60 * 1000;

export const history = writable<Activity[]>([]);
export const rules = writable<SortRule[]>([]);
export const rulesRunning = writable(false);

let store: Store | null = null;
let ready: Promise<void> | null = null;

export function initActivity(): Promise<void> {
  if (!ready) {
    ready = (async () => {
      try {
        store = await load("activity.json", { autoSave: false });
        history.set((await store.get<Activity[]>("history")) ?? []);
        rules.set((await store.get<SortRule[]>("rules")) ?? []);
      } catch {
        store = null; // browser preview: in-memory only
      }
    })();
  }
  return ready;
}

async function persist(): Promise<void> {
  if (!store) return;
  try {
    await store.set("history", get(history));
    await store.set("rules", get(rules));
    await store.save();
  } catch {
    /* ignore */
  }
}

export function recordActivity(a: Omit<Activity, "ts">): void {
  if (a.count <= 0 && !a.note) return;
  history.update((h) => [{ ...a, ts: Date.now() }, ...h].slice(0, MAX_HISTORY));
  void persist();
}

export function clearHistory(): void {
  history.set([]);
  void persist();
}

// ---- Rules ---------------------------------------------------------------

export function addRule(folder: string, mode: "type" | "date"): boolean {
  if (get(rules).some((r) => r.folder === folder)) return false;
  const id = Math.max(0, ...get(rules).map((r) => r.id)) + 1;
  rules.update((rs) => [...rs, { id, folder, mode, enabled: true }]);
  void persist();
  return true;
}

export function updateRule(id: number, p: Partial<SortRule>): void {
  rules.update((rs) => rs.map((r) => (r.id === id ? { ...r, ...p } : r)));
  void persist();
}

export function removeRule(id: number): void {
  rules.update((rs) => rs.filter((r) => r.id !== id));
  void persist();
}

/** Run one rule now; records history; returns files moved. */
export async function runRule(rule: SortRule): Promise<number> {
  try {
    const rep = await autoSortFolder(rule.folder, rule.mode, RULE_MIN_AGE_SECS);
    updateRule(rule.id, { lastRun: Date.now(), lastCount: rep.done.length, lastError: undefined });
    if (rep.done.length > 0) {
      recordActivity({
        kind: "auto",
        folder: rule.folder,
        count: rep.done.length,
        note: rep.skipped.length ? `skipped ${rep.skipped.length}` : undefined,
      });
    }
    return rep.done.length;
  } catch (e) {
    updateRule(rule.id, { lastRun: Date.now(), lastError: String(e) });
    return 0;
  }
}

export async function runAllRules(): Promise<void> {
  if (get(rulesRunning)) return;
  rulesRunning.set(true);
  try {
    for (const r of get(rules)) if (r.enabled) await runRule(r);
  } finally {
    rulesRunning.set(false);
  }
}

let timer: ReturnType<typeof setInterval> | null = null;
/** Run enabled rules at startup, then every RULE_INTERVAL_MS. Idempotent. */
export function startRuleRunner(): void {
  if (timer) return;
  void initActivity().then(runAllRules);
  timer = setInterval(() => void runAllRules(), RULE_INTERVAL_MS);
}

