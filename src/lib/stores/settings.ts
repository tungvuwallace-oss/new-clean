import { writable, get } from "svelte/store";
import { load, type Store } from "@tauri-apps/plugin-store";
import { ollamaStatus, buildFlavor, type OllamaStatus } from "../bridge";
import { isVisionModel, pickVisionModel } from "../models";

export const ollama = writable<OllamaStatus>({ running: false, models: [] });
/** Whether AI answering (Ollama) is on. */
export const aiEnabled = writable<boolean>(false);
/** Selected Ollama model. */
export const aiModel = writable<string>("");

/** Product mode. "full" = Clean + Sort + AI (index, chat, Ollama).
 *  "lite" = Clean + Sort only: no background indexing, no Ollama, no chat —
 *  light on 8GB machines. See DANH-GIA-AI-LOCAL.md (B1). */
export type AppMode = "full" | "lite";
export const appMode = writable<AppMode>("full");
/** Which binary this is. A "lite" build has no AI inside, so it is locked to
 *  Lite mode and never offers Full. */
export const flavor = writable<"full" | "lite">("full");

let store: Store | null = null;
const FILE = "settings.json";

const PREFERRED = ["qwen3:8b", "qwen3:4b", "qwen3:1.7b", "qwen2.5:7b", "qwen2.5:3b", "qwen2.5:1.5b"];

function pickDefaultModel(models: string[], saved?: string): string {
  if (saved && models.includes(saved)) return saved;
  for (const p of PREFERRED) if (models.includes(p)) return p;
  // Never default the chat to an image-only model (Qwen2.5-VL, LLaVA…).
  return models.find((m) => !isVisionModel(m) || m.startsWith("gemma3")) ?? models[0] ?? "";
}

/** Step 6: the installed model used to read images and scans ("" = none). */
export function visionModel(): string {
  return pickVisionModel(get(ollama).models);
}

/** Text size for the whole app (older eyes): normal, large, larger. */
export type TextSize = "normal" | "large" | "xlarge";
export const textSize = writable<TextSize>("normal");
export const TEXT_ZOOM: Record<TextSize, number> = { normal: 1, large: 1.15, xlarge: 1.3 };

function applyTextSize(sz: TextSize): void {
  if (typeof document !== "undefined") document.documentElement.style.setProperty("zoom", String(TEXT_ZOOM[sz]));
}

export async function setTextSize(sz: TextSize): Promise<void> {
  textSize.set(sz);
  applyTextSize(sz);
  try {
    localStorage.setItem("bz.textSize", sz);
  } catch {
    /* ignore */
  }
  try {
    await store?.set("textSize", sz);
    await store?.save();
  } catch {
    /* ignore */
  }
}

/** Ctrl/⌘ + and Ctrl/⌘ − step through the sizes; Ctrl/⌘ 0 resets. */
export function textSizeKey(e: KeyboardEvent): boolean {
  if (!(e.ctrlKey || e.metaKey) || e.altKey) return false;
  const order: TextSize[] = ["normal", "large", "xlarge"];
  const i = order.indexOf(get(textSize));
  if (e.key === "+" || e.key === "=") void setTextSize(order[Math.min(i + 1, 2)]);
  else if (e.key === "-") void setTextSize(order[Math.max(i - 1, 0)]);
  else if (e.key === "0") void setTextSize("normal");
  else return false;
  e.preventDefault();
  return true;
}

function savedTextSizeLocal(): TextSize | null {
  try {
    const v = localStorage.getItem("bz.textSize");
    return v === "large" || v === "xlarge" || v === "normal" ? v : null;
  } catch {
    return null;
  }
}
// Apply as early as possible so the first screen is already the right size.
{
  const early = savedTextSizeLocal();
  if (early) {
    textSize.set(early);
    applyTextSize(early);
  }
}

export async function initSettings(): Promise<void> {
  let savedEnabled: boolean | undefined;
  let savedModel: string | undefined;
  flavor.set(await buildFlavor());
  let savedMode: AppMode | undefined;
  try {
    store = await load(FILE, { autoSave: false });
    savedMode = await store.get<AppMode>("appMode");
    savedEnabled = await store.get<boolean>("aiEnabled");
    savedModel = await store.get<string>("aiModel");
    const sz = await store.get<TextSize>("textSize");
    if (sz && sz in TEXT_ZOOM && sz !== get(textSize)) await setTextSize(sz);
  } catch {
    store = null;
  }
  // Lite builds are always Lite. Full builds: existing installs keep the full
  // app; new users choose during onboarding.
  appMode.set(get(flavor) === "lite" || savedMode === "lite" ? "lite" : "full");
  // Lite never talks to Ollama — don't even probe it.
  if (get(appMode) === "lite") {
    aiEnabled.set(false);
    return;
  }

  const st = await ollamaStatus().catch(() => ({ running: false, models: [] }));
  ollama.set(st);
  aiModel.set(pickDefaultModel(st.models, savedModel));
  // Default: auto-enable if Ollama is running (unless the user turned it off).
  aiEnabled.set(savedEnabled !== undefined ? savedEnabled : st.running);
}

export async function refreshOllama(): Promise<void> {
  const st = await ollamaStatus().catch(() => ({ running: false, models: [] }));
  ollama.set(st);
  if (!get(aiModel)) aiModel.set(pickDefaultModel(st.models));
  // Ollama state feeds the capability tier → keep it in sync.
  void import("./capability").then((m) => m.refreshCapability());
}

/** System-wide quick-search shortcut (⌘⇧Space / Ctrl+Shift+Space). On by default. */
export const searchShortcut = writable<boolean>(true);
export const searchShortcutError = writable<string>("");

export async function applySearchShortcut(): Promise<void> {
  try {
    const saved = await store?.get<boolean>("searchShortcut");
    if (saved !== undefined && saved !== null) searchShortcut.set(saved);
  } catch {
    /* ignore */
  }
  await setSearchShortcutOn(get(searchShortcut), false);
}

export async function setSearchShortcutOn(v: boolean, save = true): Promise<void> {
  const { setSearchShortcut } = await import("../bridge");
  searchShortcut.set(v);
  searchShortcutError.set("");
  try {
    await setSearchShortcut(v);
  } catch (e) {
    searchShortcutError.set(String(e).replace(/^Error:\s*/, ""));
  }
  if (save && store) {
    try {
      await store.set("searchShortcut", v);
      await store.save();
    } catch {
      /* ignore */
    }
  }
}

async function persist(): Promise<void> {
  if (!store) return;
  try {
    await store.set("aiEnabled", get(aiEnabled));
    await store.set("aiModel", get(aiModel));
    await store.set("appMode", get(appMode));
    await store.save();
  } catch {
    /* ignore */
  }
}

export function setAiEnabled(v: boolean): void {
  aiEnabled.set(v);
  void persist();
}
export function setAiModel(m: string): void {
  aiModel.set(m);
  void persist();
}

/** True when AI answering can actually run right now. */
export function aiActive(): boolean {
  return get(appMode) === "full" && get(aiEnabled) && get(ollama).running && !!get(aiModel);
}

/** Start/stop everything AI-related so the mode takes effect immediately. */
export async function applyAppMode(mode: AppMode): Promise<void> {
  const watch = await import("./watch");
  if (mode === "lite") {
    watch.stopWorker();
    watch.stopReconcile();
    const ui = await import("./ui");
    if (get(ui.section) === "notebooks") ui.section.set("home");
  } else {
    watch.startWorker(); // process any already-discovered files right away
    void watch.runScan(); // scan for new files in parallel
    watch.startReconcile(); // periodic re-scan: new files + deletions → missing
    const { startOllamaRuntime } = await import("../bridge");
    void startOllamaRuntime().then(() => refreshOllama());
  }
}

export async function setAppMode(mode: AppMode): Promise<void> {
  if (get(flavor) === "lite") mode = "lite"; // Lite builds cannot run AI
  appMode.set(mode);
  if (mode === "lite") aiEnabled.set(false);
  await persist();
  await applyAppMode(mode);
}
