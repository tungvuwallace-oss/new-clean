import { writable } from "svelte/store";

/** Top-level app section (left nav rail). */
export type Section = "notebooks" | "topics" | "cleaner" | "tools" | "settings";
export const section = writable<Section>("notebooks");

/** Within the Notebooks section: the grid, or an open session. */
export const route = writable<"home" | "session">("home");
