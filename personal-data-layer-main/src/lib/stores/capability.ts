import { writable, get } from "svelte/store";
import { capability, type Capability } from "../bridge";

export type { Capability };

export const cap = writable<Capability | null>(null);

/** Refresh the machine capability snapshot. Called at startup and after the
 *  user installs Ollama / pulls a model. */
export async function refreshCapability(): Promise<void> {
  cap.set(await capability());
}

/** Non-reactive read of a feature flag (safe default = false). */
export function capFlag(
  key: "can_ai" | "can_overview" | "can_topic_sort" | "can_graph",
): boolean {
  const c = get(cap);
  return c ? c[key] : false;
}
