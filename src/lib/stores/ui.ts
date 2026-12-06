import { writable } from "svelte/store";

/** Top-level app section (left sidebar). "home" is the BIZZTALK start screen. */
export type Section = "home" | "notebooks" | "topics" | "cleaner" | "tools" | "settings";
export const section = writable<Section>("home");

/** Within the Notebooks section: the grid, or an open session. */
export const route = writable<"home" | "session">("home");

/** Tool ids/modes understood by ToolsView. */
export type ToolId = "archive" | "img2pdf" | "pdf" | "shrink" | "office" | "pdfsmall" | "dossier" | "watermark" | "transfer" | "vault" | "invoice" | "papers";
export type ToolMode =
  | "zip" | "unzip" | "img2pdf" | "merge" | "extract" | "split" | "rotate" | "shrink" | "office" | "pdfsmall" | "dossier" | "watermark" | "transfer" | "vault" | "invoice" | "papers";

/** Values the command box can pre-fill in a tool ("nén pdf dưới 1MB", "đóng dấu 'chỉ nộp hồ sơ'"). */
export interface ToolOpts {
  target?: number;
  text?: string;
  /** Files to put in the tool right away (e.g. opened with BIZZTALK from Finder/Explorer). */
  files?: string[];
}

/** Ask ToolsView to open a specific tool (from the home screen or the command box). */
export const toolRequest = writable<{ tool: ToolId; mode: ToolMode; opts?: ToolOpts } | null>(null);

/** Cleaner result lists the command box can jump straight to. */
export type CleanView = "big" | "dupes" | "old" | "junk" | "empty" | "similar" | "blurry" | "dark" | "shots";
/** Well-known folders the command box can name. */
export type Place = "downloads" | "desktop" | "documents" | "pictures";

/** Ask CleanerView to scan this folder right away ("Dọn nhanh"), optionally opening one list. */
export const cleanRequest = writable<{ folder: string; view?: CleanView } | null>(null);

/** Quick file search overlay: null = closed, otherwise the starting query. */
export const quickSearch = writable<string | null>(null);

export function openTool(tool: ToolId, mode: ToolMode, opts?: ToolOpts): void {
  toolRequest.set(opts ? { tool, mode, opts } : { tool, mode });
  section.set("tools");
}

export function openCleaner(folder: string | null, view?: CleanView): void {
  cleanRequest.set(folder ? { folder, view } : null);
  section.set("cleaner");
}
