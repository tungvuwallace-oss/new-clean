import { writable, derived, get } from "svelte/store";
import { load, type Store } from "@tauri-apps/plugin-store";
import { activeSessionId } from "./session";

export interface Note {
  id: number;
  text: string;
}

// Notes are kept per session and saved to notes.json (they used to vanish on restart).
const bySession = writable<Record<string, Note[]>>({});
let nid = 0;
let store: Store | null = null;
let loaded = false;

async function ensureLoaded(): Promise<void> {
  if (loaded) return;
  loaded = true;
  try {
    store = await load("notes.json", { autoSave: false });
    const saved = (await store.get<Record<string, Note[]>>("bySession")) ?? {};
    // Keep anything written before the file finished loading.
    bySession.update((cur) => {
      const merged: Record<string, Note[]> = { ...saved };
      for (const [k, v] of Object.entries(cur)) merged[k] = [...(merged[k] ?? []), ...v];
      return merged;
    });
    nid = Math.max(0, ...Object.values(get(bySession)).flat().map((n) => n.id));
  } catch {
    store = null; // dev / no store: notes stay in memory
  }
}
void ensureLoaded();

async function persist(): Promise<void> {
  await ensureLoaded();
  try {
    await store?.set("bySession", get(bySession));
    await store?.save();
  } catch {
    /* ignore */
  }
}

/** Notes for the active session. */
export const notes = derived(
  [bySession, activeSessionId],
  ([$b, $id]) => ($id ? ($b[$id] ?? []) : []),
);

export function addNote(text: string): void {
  const t = text.trim();
  if (!t) return;
  const id = get(activeSessionId);
  if (!id) return;
  bySession.update((b) => ({ ...b, [id]: [...(b[id] ?? []), { id: ++nid, text: t }] }));
  void persist();
}

export function removeNote(noteId: number): void {
  const id = get(activeSessionId);
  if (!id) return;
  bySession.update((b) => ({
    ...b,
    [id]: (b[id] ?? []).filter((n: Note) => n.id !== noteId),
  }));
  void persist();
}
