import { writable } from "svelte/store";

/** Top-level app section (left sidebar). "home" is the BIZZTALK start screen. */
export type Section = "home" | "notebooks" | "topics" | "cleaner" | "tools" | "settings";
export const section = writable<Section>("home");

/** Within the Notebooks section: the grid, or an open session. */
export const route = writable<"home" | "session">("home");

/** Tool ids/modes understood by ToolsView. */
export type ToolId = "archive" | "img2pdf" | "pdf" | "shrink" | "office" | "pdfsmall" | "dossier" | "watermark" | "transfer" | "vault" | "invoice";
export type ToolMode =
  | "zip" | "unzip" | "img2pdf" | "merge" | "extract" | "split" | "rotate" | "shrink" | "office" | "pdfsmall" | "dossier" | "watermark" | "transfer" | "vault" | "invoice";

/** Ask ToolsView to open a specific tool (from the home screen or the command box). */
export const toolRequest = writable<{ tool: ToolId; mode: ToolMode } | null>(null);

/** Ask CleanerView to scan this folder right away ("Dọn nhanh"). */
export const cleanRequest = writable<string | null>(null);

export function openTool(tool: ToolId, mode: ToolMode): void {
  toolRequest.set({ tool, mode });
  section.set("tools");
}

export function openCleaner(folder: string | null): void {
  cleanRequest.set(folder);
  section.set("cleaner");
}
