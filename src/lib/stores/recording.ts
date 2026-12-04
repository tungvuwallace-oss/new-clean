// Local AI step 4: one live recording at a time, kept outside any component so
// it keeps going while the user moves around the app.
import { writable, get } from "svelte/store";
import { startStreaming, micSupported, type LiveRecording } from "../mic";
import { audioRecStart, audioRecAppend, audioRecStop } from "../bridge";

export interface RecState {
  on: boolean;
  paused: boolean;
  secs: number;
  level: number;
  name: string;
  path: string;
  error: string;
  /** The last finished recording (to transcribe next). */
  last: { path: string; name: string; seconds: number } | null;
}

export const rec = writable<RecState>({ on: false, paused: false, secs: 0, level: 0, name: "", path: "", error: "", last: null });

let live: LiveRecording | null = null;
let tick: ReturnType<typeof setInterval> | null = null;

export const canRecord = micSupported;

export async function startRec(name: string): Promise<void> {
  if (get(rec).on) return;
  rec.update((r) => ({ ...r, error: "" }));
  try {
    const path = await audioRecStart(name);
    live = await startStreaming((b64) => audioRecAppend(b64).catch((e) => rec.update((r) => ({ ...r, error: String(e) }))));
    rec.update((r) => ({ ...r, on: true, paused: false, secs: 0, name, path }));
    tick = setInterval(() => {
      if (live) rec.update((r) => ({ ...r, secs: live!.seconds(), level: live!.level() }));
    }, 250);
  } catch (e) {
    // Microphone refused / unavailable: close the half-started file.
    await audioRecStop().catch(() => {});
    const msg = String(e);
    rec.update((r) => ({
      ...r,
      on: false,
      error: /NotAllowed|Permission|denied/i.test(msg)
        ? "Máy chưa cho phép dùng micro. Mở Cài đặt hệ thống → Quyền riêng tư → Micro, bật cho BIZZTALK rồi thử lại."
        : `Không ghi âm được: ${msg}`,
    }));
  }
}

export function pauseRec(on: boolean): void {
  live?.pause(on);
  rec.update((r) => ({ ...r, paused: on }));
}

export async function stopRec(): Promise<{ path: string; name: string; seconds: number } | null> {
  if (!live) return null;
  if (tick) clearInterval(tick);
  const l = live;
  live = null;
  await l.stop();
  try {
    const done = await audioRecStop();
    const last = { path: done.path, name: done.path.split(/[\\/]/).pop() ?? get(rec).name, seconds: done.seconds };
    rec.update((r) => ({ ...r, on: false, paused: false, level: 0, last }));
    return last;
  } catch (e) {
    rec.update((r) => ({ ...r, on: false, error: String(e) }));
    return null;
  }
}

export function fmtClock(s: number): string {
  const t = Math.floor(s);
  const h = Math.floor(t / 3600);
  const mm = String(Math.floor((t % 3600) / 60)).padStart(2, "0");
  const ss = String(t % 60).padStart(2, "0");
  return h ? `${h}:${mm}:${ss}` : `${mm}:${ss}`;
}
