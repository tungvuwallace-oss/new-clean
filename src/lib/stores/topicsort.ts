import { writable } from "svelte/store";
import type { SortProposalItem } from "../bridge";

// One folder "box" (sector) on the Topic Sort screen. Each box sorts its own
// folder independently, with its own proposal, status and undo. Kept in a store
// so the whole set survives tab switches.
/** "ai" = group by content (needs indexed docs + embeddings, optional Ollama
 *  naming); "type"/"date" = rule-based, instant, works for every file. */
export type SortMode = "ai" | "type" | "date";

export interface SortBox {
  id: number;
  folder: string;
  mode: SortMode;
  proposal: SortProposalItem[];
  proposing: boolean;
  applying: boolean;
  canUndo: boolean;
  msg: string;
}

export const sortBoxes = writable<SortBox[]>([]);

let nextId = 1;
export function newBoxId(): number {
  return nextId++;
}

/** Patch one box by id. */
export function patchBox(id: number, p: Partial<SortBox>): void {
  sortBoxes.update((boxes) => boxes.map((b) => (b.id === id ? { ...b, ...p } : b)));
}
