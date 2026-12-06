// "Giúp cải thiện BIZZTALK": consent, the local queue, sending, feedback.
// Off until the user says yes. Everything queued can be viewed and deleted in
// Cài đặt; with no collector address built in, nothing ever leaves the computer
// (the user can still copy it and send it by hand).
import { writable, get, derived } from "svelte/store";
import { load, type Store } from "@tauri-apps/plugin-store";
import { telemetryEndpoint, telemetrySend, ping, osPlatform, copyPath } from "../bridge";
import { enqueue, prune, envelope, randomId, type Level, type QueuedEvent, type EventName } from "../telemetry-core";

export const level = writable<Level>("off");
/** The user has answered the consent card (yes or no) — never ask again. */
export const asked = writable(false);
export const queue = writable<QueuedEvent[]>([]);
export const launches = writable(0);
export const hasEndpoint = writable(false);
export const lastSent = writable<number | null>(null);
export const survey = writable<Record<string, string>>({});
export const installId = writable("");

/** Ask from the 3rd launch on, once, and never while the user is new to the app. */
export const shouldAsk = derived([asked, launches], ([a, n]) => !a && n >= 3);

const BATCH = 200;
const FLUSH_EVERY = 30 * 60 * 1000;
let store: Store | null = null;
let ready: Promise<void> | null = null;
let sess = randomId();
let meta = { app: "", flavor: "", os: "" };
let saveTimer: ReturnType<typeof setTimeout> | null = null;

async function persist(): Promise<void> {
  if (!store) return;
  try {
    await store.set("level", get(level));
    await store.set("asked", get(asked));
    await store.set("queue", get(queue));
    await store.set("launches", get(launches));
    await store.set("lastSent", get(lastSent));
    await store.set("survey", get(survey));
    await store.set("id", get(installId));
    await store.save();
  } catch {
    /* ignore */
  }
}
function persistSoon(): void {
  if (saveTimer) clearTimeout(saveTimer);
  saveTimer = setTimeout(() => void persist(), 1500);
}

export function initTelemetry(flavor: string): Promise<void> {
  if (!ready) {
    ready = (async () => {
      try {
        store = await load("telemetry.json", { autoSave: false });
        level.set((await store.get<Level>("level")) ?? "off");
        asked.set((await store.get<boolean>("asked")) ?? false);
        queue.set((await store.get<QueuedEvent[]>("queue")) ?? []);
        launches.set(((await store.get<number>("launches")) ?? 0) + 1);
        lastSent.set((await store.get<number>("lastSent")) ?? null);
        survey.set((await store.get<Record<string, string>>("survey")) ?? {});
        installId.set((await store.get<string>("id")) || randomId());
      } catch {
        store = null; // browser preview: in memory only
        launches.update((n) => n + 1);
        installId.set(randomId());
      }
      hasEndpoint.set(await telemetryEndpoint());
      const os = await osPlatform().catch(() => "other");
      const app = await ping().then((c) => c.version).catch(() => "");
      meta = { app, flavor, os };
      await persist();
      if (get(hasEndpoint)) {
        setTimeout(() => void flush(), 60_000);
        setInterval(() => void flush(), FLUSH_EVERY);
      }
    })();
  }
  return ready;
}

/** Record one event — only if the user's consent level allows it (see telemetry-core). */
export function track(e: EventName, p: Record<string, unknown> = {}): void {
  const lv = get(level);
  if (lv === "off") return;
  const before = get(queue);
  const next = enqueue(before, lv, e, p);
  if (next !== before) {
    queue.set(next);
    persistSoon();
  }
}

export async function setLevel(lv: Level): Promise<void> {
  level.set(lv);
  asked.set(true);
  queue.update((q) => prune(q, lv));
  if (lv !== "off") track("consent", { level: lv });
  await persist();
}

/** "Không, cảm ơn" on the consent card. */
export async function decline(): Promise<void> {
  await setLevel("off");
}

export async function clearQueue(): Promise<void> {
  queue.set([]);
  await persist();
}

/** New anonymous id: what was sent before can no longer be linked to what comes next. */
export async function resetId(): Promise<void> {
  installId.set(randomId());
  sess = randomId();
  await persist();
}

export function pendingJson(): string {
  return JSON.stringify(envelope(get(queue), { id: get(installId), sess, level: get(level), ...meta }), null, 2);
}

/** Send what is queued (in batches). Quietly retried later when offline. */
export async function flush(): Promise<boolean> {
  if (get(level) === "off" || !get(hasEndpoint)) return false;
  let q = get(queue);
  while (q.length) {
    const part = q.slice(0, BATCH);
    const body = JSON.stringify(envelope(part, { id: get(installId), sess, level: get(level), ...meta }));
    try {
      await telemetrySend(body, "events");
    } catch {
      return false;
    }
    queue.update((cur) => cur.slice(part.length));
    q = get(queue);
    lastSent.set(Date.now());
  }
  await persist();
  return true;
}

export async function setSurvey(q: string, a: string): Promise<void> {
  survey.update((s) => ({ ...s, [q]: a }));
  track("survey", { q, a });
  await persist();
}

/** Feedback the user typed. Sent if this build has an address, otherwise copied for Zalo/email. */
export async function sendFeedback(category: string, text: string, withInfo: boolean): Promise<"sent" | "copied"> {
  const body = {
    v: 1,
    kind: "feedback",
    id: get(installId),
    cat: category,
    text: text.trim().slice(0, 4000),
    ...(withInfo ? meta : {}),
  };
  if (get(hasEndpoint)) {
    await telemetrySend(JSON.stringify(body), "feedback");
    return "sent";
  }
  await copyPath(`Góp ý cho BIZZTALK (${category}):\n${body.text}${withInfo ? `\n\n— ${meta.app} · ${meta.flavor} · ${meta.os}` : ""}`);
  return "copied";
}
