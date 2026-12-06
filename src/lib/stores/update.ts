// "Cập nhật ngay": one place that knows whether a new version exists and installs it.
// Builds with the update key install in-app (signature checked by the core); builds
// without it fall back to "Tải bản mới" (open the releases page).
// The daily check only asks GitHub "what is the latest version" — nothing about the user.
import { writable, get } from "svelte/store";
import { load, type Store } from "@tauri-apps/plugin-store";
import { ping, updateSupported, updateCheck, updateInstall, updateRestart, onUpdateProgress, osPlatform } from "../bridge";
import { checkForUpdate, releasesPage, RELEASES_REPO } from "../release";
import { dueForCheck, updateErrorText, progressPct, mbText } from "../update-core";
import { track } from "./telemetry";

export type UpdateState =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "latest" }
  | { kind: "newer"; version: string; notes: string | null; date: string | null; inApp: boolean; url: string }
  | { kind: "downloading"; version: string; pct: number | null; text: string }
  | { kind: "ready"; version: string }
  | { kind: "error"; version: string | null; message: string; url: string }
  | { kind: "failed" };

export const updateState = writable<UpdateState>({ kind: "idle" });
export const autoUpdateCheck = writable(true);
/** "Để sau" on the home banner hides it until the next launch. */
export const updateBannerHidden = writable(false);

let store: Store | null = null;
let current = "0.0.0";
let supported = false;

async function persist(patch: Record<string, unknown>): Promise<void> {
  if (!store) return;
  try {
    for (const [k, v] of Object.entries(patch)) await store.set(k, v);
    await store.save();
  } catch {
    /* ignore */
  }
}

/** Called once at launch: daily background check (when allowed). */
export async function initUpdate(): Promise<void> {
  try {
    current = (await ping()).version;
  } catch {
    /* browser preview */
  }
  try {
    supported = await updateSupported();
  } catch {
    supported = false;
  }
  let last = 0;
  try {
    store = await load("update.json", { autoSave: false });
    autoUpdateCheck.set((await store.get<boolean>("auto")) ?? true);
    last = (await store.get<number>("last")) ?? 0;
  } catch {
    store = null;
  }
  if (!get(autoUpdateCheck) || !(supported || RELEASES_REPO) || !dueForCheck(last)) return;
  // Not right at start-up: let the app open first.
  setTimeout(() => void checkNow(true), 20_000);
}

export async function setAutoUpdateCheck(on: boolean): Promise<void> {
  autoUpdateCheck.set(on);
  await persist({ auto: on });
}

export async function checkNow(background = false): Promise<UpdateState> {
  const s = get(updateState);
  if (s.kind === "downloading" || s.kind === "ready") return s;
  if (!background) updateState.set({ kind: "checking" });
  let next: UpdateState;
  if (supported) {
    try {
      const u = await updateCheck();
      next = u
        ? { kind: "newer", version: u.version, notes: u.notes, date: u.date, inApp: true, url: releasesPage() }
        : { kind: "latest" };
    } catch {
      next = await fallback();
    }
  } else {
    next = await fallback();
  }
  await persist({ last: Date.now() });
  // A quiet background check only speaks up when there is something new.
  if (!background || next.kind === "newer") updateState.set(next);
  return next;
}

async function fallback(): Promise<UpdateState> {
  const r = await checkForUpdate(current);
  if (r.kind === "newer") return { kind: "newer", version: r.version, notes: null, date: null, inApp: false, url: r.url };
  return r;
}

export async function installNow(): Promise<void> {
  const s = get(updateState);
  if (s.kind !== "newer" || !s.inApp) return;
  const version = s.version;
  updateState.set({ kind: "downloading", version, pct: null, text: "" });
  const off = await onUpdateProgress((p) => updateState.set({ kind: "downloading", version, pct: progressPct(p.done, p.total), text: mbText(p.done, p.total) }));
  try {
    await updateInstall();
    track("feature", { name: "update_install", ok: true });
    // Windows: the installer closes the app by itself. macOS: restart to finish.
    updateState.set({ kind: "ready", version });
    if ((await osPlatform()) !== "macos") setTimeout(() => void updateRestart(), 1500);
  } catch (e) {
    track("feature", { name: "update_install", ok: false });
    updateState.set({ kind: "error", version, message: updateErrorText(String(e)), url: s.url });
  } finally {
    off();
  }
}

export const restartNow = () => updateRestart();
