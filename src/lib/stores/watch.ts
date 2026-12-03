import { writable, get } from "svelte/store";
import {
  listWatchRoots,
  suggestedWatchRoots,
  addWatchRoot,
  removeWatchRoot,
  setWatchRootEnabled,
  scanWatchRoots,
  indexNextDiscovered,
  type WorkerTick,
  pickFolder,
  type WatchRoot,
} from "../bridge";
import { aiBusy } from "./chat";

export type { WatchRoot };

/** Folders the app watches for background indexing. */
export const watchRoots = writable<WatchRoot[]>([]);
/** Suggested defaults (Documents/Desktop/Downloads) with their added state. */
export const suggestedRoots = writable<WatchRoot[]>([]);
/** How many files are discovered but not yet content-indexed. */
export const pendingCount = writable<number>(0);
/** Whether the background indexer is paused by the user. */
export const workerPaused = writable<boolean>(false);
/** Human-readable worker state for the UI. */
export const workerState = writable<string>("");

export async function refreshWatchRoots(): Promise<void> {
  watchRoots.set(await listWatchRoots());
  suggestedRoots.set(await suggestedWatchRoots());
}

/** Scan watched folders (metadata-first) and update the pending count. Safe to
 *  call on app open and after changing watched folders. */
export async function runScan(): Promise<void> {
  pendingCount.set(await scanWatchRoots());
}

let reconcileTimer: ReturnType<typeof setInterval> | undefined;

/** Periodic reconciliation: re-scan watched folders every 60s to pick up new
 *  files and detect deletions (→ missing). A lightweight stand-in for a realtime
 *  filesystem watcher; runs only while the app is open. */
export function startReconcile(): void {
  if (reconcileTimer) return;
  reconcileTimer = setInterval(() => {
    void runScan();
  }, 60000);
}

export function stopReconcile(): void {
  if (reconcileTimer) {
    clearInterval(reconcileTimer);
    reconcileTimer = undefined;
  }
}

// ---- Background Worker: turns `discovered` files into `indexed`, gently ------

let workerRunning = false;

/** Start the background indexer loop. Processes ONE discovered file per tick,
 *  then re-checks resources — so it stays light on 8GB. Pauses while the user is
 *  chatting (aiBusy), while the user toggles pause, and backs off when the
 *  Resource Guard reports low RAM. Idempotent: only one loop runs. */
export function startWorker(): void {
  if (workerRunning) return;
  workerRunning = true;

  const tick = async () => {
    if (!workerRunning) return;
    try {
      const paused = get(workerPaused) === true;
      let busy = false;
      try {
        busy = get(aiBusy) === true;
      } catch {
        busy = false;
      }
      if (paused || busy) {
        workerState.set(paused ? "Đã tạm dừng" : "Nhường khi đang trả lời…");
        setTimeout(tick, 1500);
        return;
      }

      const r = await indexNextDiscovered();
      if (r.paused === "ram") {
        workerState.set("Tạm dừng do bộ nhớ cao…");
        setTimeout(tick, 4000);
        return;
      }
      pendingCount.set(r.remaining);
      if (r.remaining <= 0 && !r.processed) {
        workerState.set("");
        setTimeout(tick, 30000);
        return;
      }
      workerState.set(`Đang lập chỉ mục nền… còn ${r.remaining} file`);
      // Gentle pacing so the worker never competes hard with the user on 8GB:
      // ~1 file/sec at most, and a longer breather after a skip.
      setTimeout(tick, r.processed ? 1000 : 1500);
    } catch (e) {
      console.error("[worker] tick error", e);
      setTimeout(tick, 5000);
    }
  };

  void tick();
}

export function stopWorker(): void {
  workerRunning = false;
}

/** Add a folder via the OS picker, then scan it. */
export async function addWatchedFolder(): Promise<void> {
  const path = await pickFolder();
  if (!path) return;
  await addWatchRoot(path);
  await refreshWatchRoots();
  void runScan();
}

/** Toggle a suggested default on/off (add or remove it). */
export async function toggleSuggested(root: WatchRoot): Promise<void> {
  if (root.enabled) await removeWatchRoot(root.path);
  else await addWatchRoot(root.path);
  await refreshWatchRoots();
  void runScan();
}

export async function removeWatched(path: string): Promise<void> {
  await removeWatchRoot(path);
  await refreshWatchRoots();
  void runScan(); // recompute pending after purging the removed folder's queue
}

export async function setEnabled(path: string, enabled: boolean): Promise<void> {
  await setWatchRootEnabled(path, enabled);
  await refreshWatchRoots();
  void runScan();
}
