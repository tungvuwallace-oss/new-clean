import { writable } from "svelte/store";
import type { FileMeta, MachineSource } from "../bridge";

export interface ClarifyOption {
  label: string;
  force: "ai" | "files";
}

export interface Turn {
  id: number;
  role: "user" | "assistant";
  text: string;
  query: string;
  files: FileMeta[];
  sources: MachineSource[];
  usedAI: boolean;
  loading: boolean;
  error: string | null;
  clarify: { question: string; options: ClarifyOption[] } | null;
}

// Home "whole-machine" chat state, kept OUTSIDE the component so it survives tab
// switches. The user can leave and come back and the conversation is still there
// (they can keep typing = continue). A fresh session still starts empty.
export const homeTurns = writable<Turn[]>([]);
export const homeInput = writable("");

// Evidence from the most recent search-based answer, reused when the next turn
// is a CONTINUATION (e.g. "giải thích rõ hơn") so we don't re-search. Cleared
// implicitly by the next real search.
export interface Evidence {
  contexts: { text: string; source: string }[];
  sources: import("../bridge").MachineSource[];
}
export const lastEvidence = writable<Evidence | null>(null);
