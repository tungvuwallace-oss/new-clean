// "Giấy tờ & hạn": the list of papers with an expiry date, kept in papers.json on
// this computer only (kind, label, date, file path — never ID numbers or names).
// Reminders: a banner on the home screen, plus an OS notification when allowed —
// which also works while BIZZTALK sits in the tray ("Luôn sẵn sàng").
import { writable, get, derived } from "svelte/store";
import { load, type Store } from "@tauri-apps/plugin-store";
import { extractText } from "../bridge";
import { blocksToText } from "./docread";
import { track } from "./telemetry";
import { detectPaper, dueReminders, reminderText, statusOf, todayVN, type Paper, type Detected } from "../papers";

export const papers = writable<Paper[]>([]);
export const notifyOn = writable(true);
/** Papers expired or close to it — for the home banner. */
export const urgentPapers = derived(papers, (list) => {
  const today = todayVN();
  return list
    .filter((p) => ["expired", "soon"].includes(statusOf(p, today)))
    .sort((a, b) => (a.expires ?? "").localeCompare(b.expires ?? ""));
});

let store: Store | null = null;
let ready: Promise<void> | null = null;
const CHECK_EVERY = 6 * 3600 * 1000;

async function persist(): Promise<void> {
  if (!store) return;
  try {
    await store.set("papers", get(papers));
    await store.set("notify", get(notifyOn));
    await store.save();
  } catch {
    /* ignore */
  }
}

export function initPapers(): Promise<void> {
  if (!ready) {
    ready = (async () => {
      try {
        store = await load("papers.json", { autoSave: false });
        papers.set((await store.get<Paper[]>("papers")) ?? []);
        notifyOn.set((await store.get<boolean>("notify")) ?? true);
      } catch {
        store = null; // browser preview: in memory only
      }
      void checkReminders();
      setInterval(() => void checkReminders(), CHECK_EVERY);
    })();
  }
  return ready;
}

function newId(): string {
  return Date.now().toString(36) + Math.random().toString(36).slice(2, 7);
}

export async function addPaper(p: Omit<Paper, "id" | "added" | "notified">): Promise<Paper> {
  const full: Paper = { ...p, id: newId(), added: Date.now(), notified: [] };
  papers.update((l) => [...l, full]);
  await persist();
  track("feature", { name: "paper_add", kind: p.kind, from_file: !!p.path, dated: !!p.expires });
  void checkReminders();
  return full;
}

export async function updatePaper(id: string, patch: Partial<Paper>): Promise<void> {
  // A new date starts the reminders again.
  papers.update((l) => l.map((p) => (p.id === id ? { ...p, ...patch, ...(patch.expires !== undefined && patch.expires !== p.expires ? { notified: [] } : {}) } : p)));
  await persist();
}

export async function removePaper(id: string): Promise<void> {
  papers.update((l) => l.filter((p) => p.id !== id));
  await persist();
}

export async function setNotify(on: boolean): Promise<void> {
  notifyOn.set(on);
  if (on) await askNotifyPermission();
  await persist();
}

/** Read a file (PDF, photo of the card — OCR runs on the computer) and guess kind + expiry. */
export async function readPaper(path: string): Promise<Detected | null> {
  const name = path.split(/[\\/]/).pop() ?? "";
  try {
    const ex = await extractText(path);
    return detectPaper(ex.ok ? blocksToText(ex.blocks) : "", name);
  } catch {
    return detectPaper("", name);
  }
}

async function notification() {
  try {
    return await import("@tauri-apps/plugin-notification");
  } catch {
    return null;
  }
}

export async function askNotifyPermission(): Promise<boolean> {
  const n = await notification();
  if (!n) return false;
  try {
    if (await n.isPermissionGranted()) return true;
    return (await n.requestPermission()) === "granted";
  } catch {
    return false;
  }
}

/** Show due reminders (once per threshold) as OS notifications. */
export async function checkReminders(): Promise<void> {
  const due = dueReminders(get(papers), todayVN());
  if (!due.length) return;
  if (get(notifyOn)) {
    const n = await notification();
    let ok = false;
    try {
      ok = !!n && (await n.isPermissionGranted());
    } catch {
      ok = false;
    }
    if (n && ok) {
      for (const r of due) {
        const { title, body } = reminderText(r);
        try {
          n.sendNotification({ title, body });
        } catch {
          /* ignore */
        }
      }
    }
  }
  const shown = new Map(due.map((r) => [r.paper.id, r.threshold]));
  papers.update((l) => l.map((p) => (shown.has(p.id) ? { ...p, notified: [...(p.notified ?? []), shown.get(p.id)!] } : p)));
  await persist();
}
