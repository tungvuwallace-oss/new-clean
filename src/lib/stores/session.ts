import { writable, derived, get } from "svelte/store";
import { track } from "./telemetry";
import { fileMix } from "../telemetry-core";
import { load, type Store } from "@tauri-apps/plugin-store";
import { tr } from "../i18n";
import {
  activateIndex,
  deleteIndex,
  indexStats,
  indexText,
  syncSessionRefs,
  pipelineOutdated,
  embedPending,
  scanFolder,
  describeFiles,
  describeDropped,
  cancelIndexing,
} from "../bridge";
import type { FileEntry, FolderScan } from "../bridge";

export interface FolderEntry {
  path: string;
  name: string;
  files: FileEntry[];
}

export interface SessionState {
  folders: FolderEntry[];
  looseFiles: FileEntry[];
}

/** A named work session (notebook) with its own sources + isolated index. */
export interface WorkSession {
  id: string;
  name: string;
  createdAt: number;
  folders: FolderEntry[];
  looseFiles: FileEntry[];
  /** Step 3: what this workspace is for ("mon_hoc", "luan_an", "van_phong"…). */
  kind?: string;
}

interface SessionsData {
  sessions: WorkSession[];
  activeId: string | null;
}

const EMPTY: SessionState = { folders: [], looseFiles: [] };

const data = writable<SessionsData>({ sessions: [], activeId: null });

export const selectedPath = writable<string | null>(null);

/** File currently shown in the preview pane (may be any file on disk, not just
 * a session member — the machine tree can preview anything). */
export const previewFile = writable<FileEntry | null>(null);

function entryToFile(e: {
  path: string;
  name: string;
  kind: FileEntry["kind"];
  size: number;
}): FileEntry {
  return {
    path: e.path,
    name: e.name,
    ext: e.name.includes(".") ? e.name.split(".").pop()!.toLowerCase() : "",
    kind: e.kind,
    size: e.size,
    modified: null,
  };
}

/** Index status text for the active session ("N đoạn · M tài liệu"), or null. */
export const indexStatus = writable<string | null>(null);

export async function refreshIndexStatus(): Promise<void> {
  try {
    const [docs, chunks] = await indexStats();
    indexStatus.set(chunks > 0 ? `${chunks} đoạn · ${docs} tài liệu` : null);
  } catch {
    indexStatus.set(null);
  }
}

/** Whether an indexing pass is currently running. */
export const indexing = writable(false);
/** Seconds elapsed in the current indexing pass (for live feedback). */
export const indexElapsedSec = writable(0);
let indexPending = false;
let embedStop = false;
let elapsedTimer: ReturnType<typeof setInterval> | undefined;

function errText(e: unknown): string {
  if (e && typeof e === "object" && "message" in e)
    return String((e as { message: unknown }).message);
  return String(e);
}

/** Stop indexing: cancels phase A and halts the background embedding loop. */
export async function stopIndexing(): Promise<void> {
  indexPending = false;
  embedStop = true;
  try {
    await cancelIndexing();
  } catch {
    /* ignore */
  }
}

/** Two-phase index of the active session's documents:
 *  A) store text (+FTS) — fast, keyword search works right away;
 *  B) embeddings fill in the background for semantic search. */
/** If the active session has documents indexed by an older pipeline, quietly
 *  re-index them in the background (non-blocking; search stays usable). */
/** Ensure the active session's documents are present in the GLOBAL index and
 *  linked to this session. Re-indexes missing/outdated docs (is_current skips
 *  unchanged+current ones cheaply), which also migrates old per-session content
 *  into global.db the first time a legacy session is opened. Non-blocking. */
export async function maybeUpgradeIndex(): Promise<void> {
  try {
    // First, reconcile references so files already in the global index are
    // searchable in this session immediately (independent of indexing timing).
    const s = get(session);
    const sid = get(data).activeId;
    if (sid) await syncSessionRefs(sid, documentPaths(s));
    const outdated = await pipelineOutdated();
    if (outdated > 0) {
      indexStatus.set(`Đang nâng cấp chỉ mục (${outdated} tài liệu)…`);
    }
    void runIndex();
  } catch {
    /* ignore */
  }
}

export async function runIndex(): Promise<void> {
  const paths = documentPaths(get(session));
  if (!paths.length) return;
  if (get(indexing)) {
    indexPending = true;
    return;
  }
  indexing.set(true);
  indexElapsedSec.set(0);
  embedStop = false;
  const startedAt = Date.now();
  clearInterval(elapsedTimer);
  elapsedTimer = setInterval(
    () => indexElapsedSec.set(Math.floor((Date.now() - startedAt) / 1000)),
    1000,
  );

  try {
    // Phase A — text only (fast).
    indexStatus.set("Đang đọc văn bản…");
    const r = await indexText(paths);
    if (r.cancelled) {
      indexStatus.set("Đã huỷ (đã lưu phần đã xong)");
    } else {
      // Phase B — background embedding, batch by batch.
      let guard = 0;
      while (!embedStop && guard++ < 200000) {
        const s = await embedPending();
        if (s.done) {
          indexStatus.set(`${s.total} đoạn · ${r.total_documents} tài liệu · sẵn sàng`);
          // After indexing, build the document Summary Index in the background.
          void import("./summaries").then((m) => m.buildSummaryIndex());
          break;
        }
        indexStatus.set(`Sẵn sàng tìm · đang ngấm AI ${s.embedded}/${s.total}…`);
        await new Promise((res) => setTimeout(res, 15));
      }
      if (embedStop) indexStatus.set("Tạm dừng ngấm AI (tìm từ khoá vẫn chạy)");
    }
  } catch (e) {
    indexStatus.set(`Lỗi: ${errText(e)}`);
  } finally {
    clearInterval(elapsedTimer);
    indexing.set(false);
    if (indexPending) {
      indexPending = false;
      void runIndex();
    }
  }
}

// --- derived views ---
export const sessionList = derived(data, (d) => d.sessions);
export const activeSessionId = derived(data, (d) => d.activeId);
export const activeSessionKind = derived(data, (d) => d.sessions.find((s) => s.id === d.activeId)?.kind ?? "chung");

/** Set what the active workspace is for (changes quick actions + AI tone). */
export function setSessionKind(kind: string): void {
  data.update((d) => {
    const next = { ...d, sessions: d.sessions.map((s) => (s.id === d.activeId ? { ...s, kind } : s)) };
    void persist(next);
    return next;
  });
}
export const activeSessionName = derived(
  data,
  (d) => d.sessions.find((s) => s.id === d.activeId)?.name ?? "",
);
/** The active session's sources — the shape the rest of the app already uses. */
export const session = derived(data, (d) => {
  const a = d.sessions.find((s) => s.id === d.activeId);
  return a ? ({ folders: a.folders, looseFiles: a.looseFiles } as SessionState) : EMPTY;
});

/** Flat list of all document files in the active session (for compare). */
export const sessionDocuments = derived(session, (s) => {
  const docs: FileEntry[] = [];
  const seen = new Set<string>();
  const add = (f: FileEntry) => {
    if (f.kind === "document" && !seen.has(f.path)) {
      seen.add(f.path);
      docs.push(f);
    }
  };
  s.looseFiles.forEach(add);
  s.folders.forEach((fo) => fo.files.forEach(add));
  return docs;
});

/** Everything "Hỏi tài liệu" can read in the active session: documents AND
 *  images (images are read through OCR). sessionDocuments stays documents-only
 *  for compare. */
export const sessionSources = derived(session, (s) => {
  const out: FileEntry[] = [];
  const seen = new Set<string>();
  const add = (f: FileEntry) => {
    if ((f.kind === "document" || f.kind === "image") && !seen.has(f.path)) {
      seen.add(f.path);
      out.push(f);
    }
  };
  s.looseFiles.forEach(add);
  s.folders.forEach((fo) => fo.files.forEach(add));
  return out;
});

let store: Store | null = null;
const FILE = "sessions.json";
const KEY = "sessions";

function genId(): string {
  return `s_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 7)}`;
}

function makeSession(name: string): WorkSession {
  return { id: genId(), name, createdAt: Date.now(), folders: [], looseFiles: [] };
}

async function persist(d: SessionsData): Promise<void> {
  if (!store) return;
  try {
    await store.set(KEY, d);
    await store.save();
  } catch {
    /* ignore */
  }
}

function mutateActive(fn: (s: WorkSession) => WorkSession): void {
  data.update((d) => {
    const idx = d.sessions.findIndex((s) => s.id === d.activeId);
    if (idx < 0) return d;
    const sessions = d.sessions.slice();
    sessions[idx] = fn(sessions[idx]);
    const next = { ...d, sessions };
    void persist(next);
    return next;
  });
}

export async function initSession(): Promise<void> {
  try {
    store = await load(FILE, { autoSave: false });
    const saved = await store.get<SessionsData>(KEY);
    if (saved && saved.sessions && saved.sessions.length) {
      const activeId =
        saved.activeId && saved.sessions.some((s) => s.id === saved.activeId)
          ? saved.activeId
          : saved.sessions[0].id;
      data.set({ sessions: saved.sessions, activeId });
    } else {
      const def = makeSession(tr("sess.first"));
      const d = { sessions: [def], activeId: def.id };
      data.set(d);
      void persist(d);
    }
  } catch {
    // browser (no Tauri): in-memory default
    const def = makeSession(tr("sess.first"));
    data.set({ sessions: [def], activeId: def.id });
    store = null;
  }
  const active = get(data).activeId;
  if (active) {
    try {
      await activateIndex(active);
    } catch {
      /* not in Tauri */
    }
  }
  await refreshIndexStatus();
  // Make sure the restored session's docs are in the global index (+migrate).
  void maybeUpgradeIndex();
}

export async function switchSession(id: string): Promise<void> {
  data.update((d) => {
    if (!d.sessions.some((s) => s.id === id)) return d;
    const next = { ...d, activeId: id };
    void persist(next);
    return next;
  });
  selectedPath.set(null);
  previewFile.set(null);
  try {
    await activateIndex(id);
  } catch {
    /* ignore */
  }
  await refreshIndexStatus();
  // Re-index in the background if this session has docs from an older pipeline
  // (version-aware skip means unchanged+current docs are skipped cheaply).
  void maybeUpgradeIndex();
}

export async function createSession(name?: string): Promise<void> {
  const s = makeSession(name?.trim() || tr("sess.new"));
  data.update((d) => {
    const next = { sessions: [...d.sessions, s], activeId: s.id };
    void persist(next);
    return next;
  });
  selectedPath.set(null);
  previewFile.set(null);
  try {
    await activateIndex(s.id);
  } catch {
    /* ignore */
  }
  await refreshIndexStatus();
}

export function renameSession(id: string, name: string): void {
  const nm = name.trim();
  if (!nm) return;
  data.update((d) => {
    const next = {
      ...d,
      sessions: d.sessions.map((s) => (s.id === id ? { ...s, name: nm } : s)),
    };
    void persist(next);
    return next;
  });
}

export async function deleteSession(id: string): Promise<void> {
  let newActive: string | null = null;
  let changed = false;
  data.update((d) => {
    if (d.sessions.length <= 1) return d; // keep at least one
    changed = true;
    const remaining = d.sessions.filter((s) => s.id !== id);
    newActive = d.activeId === id ? remaining[0].id : d.activeId;
    const next = { sessions: remaining, activeId: newActive };
    void persist(next);
    return next;
  });
  if (!changed) return;
  try {
    await deleteIndex(id);
  } catch {
    /* ignore */
  }
  if (newActive) {
    selectedPath.set(null);
    previewFile.set(null);
    try {
      await activateIndex(newActive);
    } catch {
      /* ignore */
    }
    await refreshIndexStatus();
    void reconcileRefs();
  }
}

// --- mutators on the active session ---
export function addFolder(scan: FolderScan): void {
  mutateActive((s) =>
    s.folders.some((f) => f.path === scan.path)
      ? s
      : { ...s, folders: [...s.folders, { path: scan.path, name: scan.name, files: scan.files }] },
  );
}

export function addLooseFiles(files: FileEntry[]): void {
  mutateActive((s) => {
    const seen = new Set(s.looseFiles.map((f) => f.path));
    const add = files.filter((f) => !seen.has(f.path));
    return add.length ? { ...s, looseFiles: [...s.looseFiles, ...add] } : s;
  });
}

/** Reconcile the active session's document references in the global index with
 *  its current file list. Called after add/remove so scope=session search stays
 *  in sync without waiting for the next session open. */
export async function reconcileRefs(): Promise<void> {
  try {
    const sid = get(data).activeId;
    if (sid) await syncSessionRefs(sid, documentPaths(get(session)));
  } catch {
    /* ignore */
  }
}

export function removeFolder(path: string): void {
  mutateActive((s) => ({ ...s, folders: s.folders.filter((f) => f.path !== path) }));
  void reconcileRefs();
}

export function removeLooseFile(path: string): void {
  mutateActive((s) => ({ ...s, looseFiles: s.looseFiles.filter((f) => f.path !== path) }));
  void reconcileRefs();
}

/** Is this folder path part of the active session's scope? */
export function isFolderMember(s: SessionState, path: string): boolean {
  return s.folders.some((f) => f.path === path);
}
/** Is this file path part of the active session's scope? */
export function isFileMember(s: SessionState, path: string): boolean {
  return s.looseFiles.some((f) => f.path === path);
}

const CONFIRM_THRESHOLD = 15;

/** Add a mix of dropped/picked paths (folders scanned, files added), then index. */
export async function addDroppedPaths(paths: string[]): Promise<void> {
  if (!paths.length) return;
  for (const m of fileMix(paths.map((path) => ({ path })))) track("file_mix", { ...m, where: "ask" });
  let entries: { path: string; name: string; is_dir: boolean; kind: string | null; size: number }[] = [];
  try {
    entries = await describeDropped(paths);
  } catch {
    return;
  }
  for (const fo of entries.filter((e) => e.is_dir)) {
    if (!isFolderMember(get(session), fo.path)) {
      try {
        addFolder(await scanFolder(fo.path));
      } catch {
        /* skip */
      }
    }
  }
  const looseInput = entries.filter((e) => !e.is_dir).map((e) => e.path);
  if (looseInput.length) {
    try {
      const fes = await describeFiles(looseInput);
      const existing = new Set(get(session).looseFiles.map((f) => f.path));
      addLooseFiles(fes.filter((f) => !existing.has(f.path)));
    } catch {
      /* skip */
    }
  }
  void runIndex();
}

/** Toggle a folder in/out of the active session's AI scope, then re-index.
 * For large folders, asks for confirmation first since indexing many
 * documents takes real time on modest hardware. */
export async function toggleFolderMembership(path: string): Promise<void> {
  if (isFolderMember(get(session), path)) {
    removeFolder(path);
    void runIndex();
    return;
  }

  const scan = await scanFolder(path);
  const docCount = scan.files.filter((f) => f.kind === "document").length;
  if (docCount > CONFIRM_THRESHOLD) {
    const ok = confirm(
      `Thư mục "${scan.name}" có ${docCount} tài liệu. Lập chỉ mục có thể mất một lúc (máy sẽ chạy nền, bạn có thể huỷ giữa chừng). Tiếp tục?`,
    );
    if (!ok) return;
  }
  addFolder(scan);
  void runIndex();
}

/** Toggle a file in/out of the active session's AI scope, then re-index. */
export async function toggleFileMembership(entry: {
  path: string;
  name: string;
  kind: FileEntry["kind"];
  size: number;
}): Promise<void> {
  if (isFileMember(get(session), entry.path)) {
    removeLooseFile(entry.path);
  } else {
    try {
      const fe = await describeFiles([entry.path]);
      addLooseFiles(fe.length ? fe : [entryToFile(entry)]);
    } catch {
      addLooseFiles([entryToFile(entry)]);
    }
  }
  void runIndex();
}

// --- helpers (operate on a SessionState) ---
export function totalFiles(s: SessionState): number {
  return s.looseFiles.length + s.folders.reduce((n, f) => n + f.files.length, 0);
}

export interface SessionStats {
  countByKind: Record<FileEntry["kind"], number>;
  totalBytes: number;
  totalCount: number;
  folderCount: number;
}

export function sessionStats(s: SessionState): SessionStats {
  const countByKind: Record<FileEntry["kind"], number> = {
    document: 0,
    image: 0,
    audio: 0,
    video: 0,
  };
  let totalBytes = 0;
  let totalCount = 0;
  const tally = (f: FileEntry) => {
    countByKind[f.kind] += 1;
    totalBytes += f.size;
    totalCount += 1;
  };
  s.looseFiles.forEach(tally);
  s.folders.forEach((folder) => folder.files.forEach(tally));
  return { countByKind, totalBytes, totalCount, folderCount: s.folders.length };
}

export function findFile(s: SessionState, path: string): FileEntry | null {
  const loose = s.looseFiles.find((f) => f.path === path);
  if (loose) return loose;
  for (const folder of s.folders) {
    const hit = folder.files.find((f) => f.path === path);
    if (hit) return hit;
  }
  return null;
}

export function documentPaths(s: SessionState): string[] {
  // Documents + images: images go through OCR (T7) and join the text index.
  const indexable = (k: string) => k === "document" || k === "image";
  const out: string[] = [];
  for (const f of s.looseFiles) if (indexable(f.kind)) out.push(f.path);
  for (const folder of s.folders)
    for (const f of folder.files) if (indexable(f.kind)) out.push(f.path);
  return out;
}

// DEV-only hook for exercising the UI without a Tauri backend.
if (import.meta.env.DEV && typeof window !== "undefined") {
  (window as unknown as { __pdl?: unknown }).__pdl = {
    session,
    selectedPath,
    previewFile,
    sessionList,
    activeSessionId,
    addFolder,
    addLooseFiles,
    removeFolder,
    removeLooseFile,
    createSession,
    switchSession,
    renameSession,
    deleteSession,
  };
}
