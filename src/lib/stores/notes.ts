import { writable, derived, get } from "svelte/store";
import { activeSessionId } from "./session";

export interface Note {
  id: number;
  text: string;
}

// Notes are kept per session (in-memory, like chat).
const bySession = writable<Record<string, Note[]>>({});
let nid = 0;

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
}

export function removeNote(noteId: number): void {
  const id = get(activeSessionId);
  if (!id) return;
  bySession.update((b) => ({
    ...b,
    [id]: (b[id] ?? []).filter((n: Note) => n.id !== noteId),
  }));
}
