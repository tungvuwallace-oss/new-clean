import { writable, get } from "svelte/store";
import { load, type Store } from "@tauri-apps/plugin-store";
import { ollamaStatus, type OllamaStatus } from "../bridge";

export const ollama = writable<OllamaStatus>({ running: false, models: [] });
/** Whether AI answering (Ollama) is on. */
export const aiEnabled = writable<boolean>(false);
/** Selected Ollama model. */
export const aiModel = writable<string>("");

let store: Store | null = null;
const FILE = "settings.json";

const PREFERRED = ["qwen3:4b", "qwen2.5:3b", "qwen2.5:1.5b"];

function pickDefaultModel(models: string[], saved?: string): string {
  if (saved && models.includes(saved)) return saved;
  for (const p of PREFERRED) if (models.includes(p)) return p;
  return models[0] ?? "";
}

export async function initSettings(): Promise<void> {
  let savedEnabled: boolean | undefined;
  let savedModel: string | undefined;
  try {
    store = await load(FILE, { autoSave: false });
    savedEnabled = await store.get<boolean>("aiEnabled");
    savedModel = await store.get<string>("aiModel");
  } catch {
    store = null;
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

async function persist(): Promise<void> {
  if (!store) return;
  try {
    await store.set("aiEnabled", get(aiEnabled));
    await store.set("aiModel", get(aiModel));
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
  return get(aiEnabled) && get(ollama).running && !!get(aiModel);
}
