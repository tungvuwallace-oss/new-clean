import { invoke, convertFileSrc } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { revealItemInDir, openUrl } from "@tauri-apps/plugin-opener";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

/**
 * The Rust <-> UI bridge. The UI only ever talks to the core through here.
 */

export interface CoreInfo {
  name: string;
  version: string;
}

/** Ask the Rust core who it is. Throws if the core is unreachable. */
export async function ping(): Promise<CoreInfo> {
  return await invoke<CoreInfo>("ping");
}

// ---- T1: session sources -------------------------------------------------

export type SourceKind = "document" | "image" | "audio" | "video";

export interface FileEntry {
  path: string;
  name: string;
  ext: string;
  kind: SourceKind;
  size: number;
  /** Unix seconds, if the OS reported a modified time. */
  modified: number | null;
}

export interface FolderScan {
  path: string;
  name: string;
  files: FileEntry[];
  truncated: boolean;
}

/** Open the OS folder picker. Returns the chosen path, or null if cancelled. */
export async function pickFolder(): Promise<string | null> {
  try {
    const res = await open({ directory: true, multiple: false });
    return typeof res === "string" ? res : null;
  } catch (e) {
    if (import.meta.env.DEV) return "/Users/mac/Downloads";
    throw e;
  }
}

/** Open the OS file picker (multi-select). Returns chosen paths. */
export async function pickFiles(): Promise<string[]> {
  const res = await open({ directory: false, multiple: true });
  if (!res) return [];
  return Array.isArray(res) ? (res as string[]) : [res as string];
}

/** File picker with optional type filter. `multiple=false` → at most one path. */
export async function pickFilesOf(filters?: { name: string; extensions: string[] }[], multiple = true): Promise<string[]> {
  try {
    const res = await open({ directory: false, multiple, filters });
    if (!res) return [];
    return Array.isArray(res) ? (res as string[]) : [res as string];
  } catch (e) {
    if (import.meta.env.DEV) {
      const ext = filters?.[0]?.extensions?.[0] ?? "pdf";
      return multiple ? [`/Users/mac/Downloads/tai-lieu-1.${ext}`, `/Users/mac/Downloads/tai-lieu-2.${ext}`] : [`/Users/mac/Downloads/tai-lieu.${ext}`];
    }
    throw e;
  }
}

/** Scan a folder for supported files (metadata only, no content read). */
export async function scanFolder(path: string): Promise<FolderScan> {
  return await invoke<FolderScan>("scan_folder", { path });
}

/** Describe loose files picked directly (metadata only). */
export async function describeFiles(paths: string[]): Promise<FileEntry[]> {
  if (paths.length === 0) return [];
  return await invoke<FileEntry[]>("describe_files", { paths });
}

// ---- Preview helpers -------------------------------------------------

/**
 * Turn a local file path into a URL the webview can render directly
 * (asset:// protocol — streams from disk, doesn't load the file into JS
 * memory). Used for images/audio/video/PDF "quick look" style preview.
 *
 * Never throws: if the asset bridge isn't available (e.g. this code runs
 * outside a real Tauri window), returns "" so the UI falls back gracefully
 * instead of getting stuck on a render error.
 */
export function previewSrc(path: string): string {
  try {
    return convertFileSrc(path);
  } catch {
    return "";
  }
}

/** Reveal a file in Finder (macOS) / Explorer (Windows). */
export async function revealInFileManager(path: string): Promise<void> {
  await revealItemInDir(path);
}

/** Canary check: can the app read Desktop/Documents/Downloads? (macOS TCC) */
export async function checkDiskAccess(): Promise<boolean> {
  try {
    return await invoke<boolean>("check_disk_access");
  } catch (e) {
    if (import.meta.env.DEV) return false; // show the banner in DEV previews
    return true; // fail open — don't nag if we can't tell
  }
}

/** Open the OS's file-access privacy settings (macOS Privacy & Security,
 * Windows Security). Best-effort — the exact pane can vary by OS version. */
export async function openPrivacySettings(): Promise<void> {
  const mac = navigator.userAgent.includes("Mac");
  const url = mac
    ? "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles"
    : "ms-settings:windowsdefender";
  await openUrl(url);
}

/** Open one of the OS settings pages (FileVault, Device encryption…). */
export async function openSettingsUrl(url: string): Promise<void> {
  if (!/^(x-apple\.systempreferences:|ms-settings:)/.test(url)) return;
  await openUrl(url);
}

/** "Kiểm tra bảo mật" — read-only look at disk encryption, vault, backups, loose ID papers. */
export async function securityCheck(): Promise<import("./security").SecurityReport> {
  return await invoke("security_check");
}

/** Is a statistics address built into this copy? (false → nothing is ever sent) */
export async function telemetryEndpoint(): Promise<boolean> {
  try {
    return await invoke<boolean>("telemetry_endpoint");
  } catch {
    return false;
  }
}
/** Send one agreed batch ("events") or one piece of feedback the user wrote ("feedback"). */
export async function telemetrySend(body: string, kind: "events" | "feedback"): Promise<void> {
  await invoke("telemetry_send", { body, kind });
}

/** Open a web page in the user's browser. */
export async function openExternal(url: string): Promise<void> {
  if (!/^https:\/\//.test(url)) return;
  await openUrl(url);
}

/** Copy a path to the system clipboard. */
export async function copyPath(path: string): Promise<void> {
  await writeText(path);
}

// ---- T2: text extraction -------------------------------------------------

export interface TextBlock {
  index: number;
  text: string;
  /** Position reference for grounding, e.g. "Trang 2", "Đoạn 5", "Dòng 12". */
  locator: string;
  page: number | null;
}

export interface Extraction {
  path: string;
  ext: string;
  blocks: TextBlock[];
  char_count: number;
  ok: boolean;
  error: string | null;
}

/** Extract normalized text blocks from a supported document. */
export async function extractText(path: string): Promise<Extraction> {
  return await invoke<Extraction>("extract_text", { path });
}

// ---- T3: indexing --------------------------------------------------------

export interface IndexReport {
  indexed: number;
  skipped: number;
  failed: number;
  chunks_added: number;
  total_documents: number;
  total_chunks: number;
  elapsed_ms: number;
  cancelled: boolean;
  error: string | null;
}

/** Chunk + embed + index the given document paths (incremental, safe to re-run). */
export async function indexSources(paths: string[]): Promise<IndexReport> {
  return await invoke<IndexReport>("index_sources", { paths });
}

/** Phase A: store text (+ FTS) only — fast, makes keyword search usable now. */
export async function indexText(paths: string[]): Promise<IndexReport> {
  return await invoke<IndexReport>("index_text", { paths });
}

export interface EmbedStatus {
  embedded: number;
  total: number;
  done: boolean;
}

/** Phase B: embed one batch of pending chunks. Call until `done`. */
export async function embedPending(): Promise<EmbedStatus> {
  return await invoke<EmbedStatus>("embed_pending");
}

/** Stop the current indexing pass after the in-flight file. */
export async function cancelIndexing(): Promise<void> {
  await invoke("cancel_indexing");
}

/** Count how many of the given paths are indexable documents. */
export async function countDocuments(paths: string[]): Promise<number> {
  return await invoke<number>("count_documents", { paths });
}

/** Current [documents, chunks] counts in the index. */
export async function indexStats(): Promise<[number, number]> {
  return await invoke<[number, number]>("index_stats");
}

// ---- T4: semantic search -------------------------------------------------

export interface SearchHit {
  chunk_id: number;
  doc_id: number;
  doc_path: string;
  doc_name: string;
  locator: string;
  page: number | null;
  text: string;
  parent_text: string;
  from_vector: boolean;
  from_keyword: boolean;
}

/** Hybrid semantic + keyword search over the index. */
export async function search(query: string, limit = 15, scope: "session" | "whole" = "session"): Promise<SearchHit[]> {
  return await invoke<SearchHit[]>("search", { query, limit, scope });
}

export type GlobalHit = SearchHit;

/** Whole-index content search (chat tổng) — unified with search(scope=whole). */
export async function searchAll(query: string, limit = 20): Promise<GlobalHit[]> {
  return await invoke<SearchHit[]>("search", { query, limit, scope: "whole" });
}

// ---- Nền-2: per-session index -------------------------------------------

/** Open & activate the index DB for a session (creates it if missing). */
export async function activateIndex(sessionId: string): Promise<void> {
  await invoke("activate_index", { sessionId });
}

/** Delete a session's index file. */
export async function deleteIndex(sessionId: string): Promise<void> {
  await invoke("delete_index", { sessionId });
}

/** Subscribe to indexing progress events. Returns an unlisten function. */
export async function onIndexProgress(
  cb: (done: number, total: number) => void,
): Promise<UnlistenFn> {
  return await listen<{ done: number; total: number }>(
    "index-progress",
    (e) => cb(e.payload.done, e.payload.total),
  );
}

export interface WorkerTick {
  processed: boolean;
  path: string | null;
  remaining: number;
  paused: string | null;
}

/** Index one discovered file in the background. Returns progress + guard state. */
export async function indexNextDiscovered(): Promise<WorkerTick> {
  try {
    const r = await invoke<WorkerTick>("index_next_discovered");
    return r;
  } catch (e) {
    console.error("[bridge] index_next_discovered failed", e);
    return { processed: false, path: null, remaining: 0, paused: null };
  }
}

/** Scan enabled watched folders (metadata-first). Returns pending count. */
export async function scanWatchRoots(): Promise<number> {
  try {
    return await invoke<number>("scan_watch_roots");
  } catch {
    return 0;
  }
}

export interface FileNameHit {
  path: string;
  name: string;
  status: string; // 'indexed' | 'discovered' | 'skipped_large'
}

/** Filename/path search over the index (includes not-yet-indexed files). */
export async function filenameIndexSearch(query: string, limit = 20): Promise<FileNameHit[]> {
  try {
    return await invoke<FileNameHit[]>("filename_index_search", { query, limit });
  } catch {
    return [];
  }
}

export interface WatchRoot {
  path: string;
  name: string;
  enabled: boolean;
}

/** Folders the app watches for background indexing (Step 2). */
export async function listWatchRoots(): Promise<WatchRoot[]> {
  try {
    return await invoke<WatchRoot[]>("list_watch_roots");
  } catch {
    return [];
  }
}

/** Suggested default folders (Documents/Desktop/Downloads) + whether added. */
export async function suggestedWatchRoots(): Promise<WatchRoot[]> {
  try {
    return await invoke<WatchRoot[]>("suggested_watch_roots");
  } catch {
    return [];
  }
}

export async function addWatchRoot(path: string): Promise<void> {
  await invoke("add_watch_root", { path });
}

export async function removeWatchRoot(path: string): Promise<void> {
  await invoke("remove_watch_root", { path });
}

export async function setWatchRootEnabled(path: string, enabled: boolean): Promise<void> {
  await invoke("set_watch_root_enabled", { path, enabled });
}

export interface CleanupCounts {
  orphan: number;
  failed: number;
  missing: number;
}

/** Counts of removable index data (orphan / failed / missing). */
export async function cleanupCounts(): Promise<CleanupCounts> {
  try {
    return await invoke<CleanupCounts>("cleanup_counts");
  } catch {
    return { orphan: 0, failed: 0, missing: 0 };
  }
}

/** Permanently purge one cleanup group. Returns how many docs were removed. */
export async function cleanupPurge(kind: "orphan" | "failed" | "missing"): Promise<number> {
  return await invoke<number>("cleanup_purge", { kind });
}

export interface TopicDoc {
  id: number;
  name: string;
  path: string;
}
export interface TopicGroup {
  id: number;
  label: string;
  docs: TopicDoc[];
}

/** Re-cluster indexed documents into topics (virtual view — files untouched). */
export async function rebuildTopics(): Promise<number> {
  return await invoke<number>("rebuild_topics");
}

/** Current topic view: topics with member documents. */
export async function topicView(): Promise<TopicGroup[]> {
  try {
    return await invoke<TopicGroup[]>("topic_view");
  } catch {
    return [];
  }
}

export interface SortProposalItem {
  doc_id: number;
  name: string;
  path: string;
  topic: string;
}

export interface IndexProgress {
  indexed: number;
  pending: number;
}

export interface UserProfile {
  display_name: string;
  occupation: string;
  purpose: string;
  language: string;
  answer_style: string;
}

/** Whether first-run onboarding is done. */
export async function isOnboarded(): Promise<boolean> {
  try {
    return await invoke<boolean>("is_onboarded");
  } catch {
    return true; // fail open — never block the app if we can't tell
  }
}

/** Mark onboarding complete (flag only; never touches the index). */
export async function setOnboarded(): Promise<void> {
  await invoke("set_onboarded");
}

/** Get the user profile (local cache; server source of truth when available). */
export async function getProfile(): Promise<UserProfile> {
  try {
    return await invoke<UserProfile>("get_profile");
  } catch {
    return { display_name: "", occupation: "", purpose: "", language: "", answer_style: "" };
  }
}

/** Save the user profile (local cache + server when available). */
export async function setProfile(profile: UserProfile): Promise<void> {
  await invoke("set_profile", { profile });
}

/** Content-indexing progress for status banners. */
export async function indexProgress(): Promise<IndexProgress> {
  try {
    return await invoke<IndexProgress>("index_progress");
  } catch {
    return { indexed: 0, pending: 0 };
  }
}

export interface RootProgress {
  path: string;
  done: number;
  total: number;
}

/** Per-watch-root indexing progress for per-folder progress bars. */
export async function watchRootProgress(): Promise<RootProgress[]> {
  try {
    return await invoke<RootProgress[]>("watch_root_progress");
  } catch {
    return [];
  }
}

/** Propose a topic sort for indexed files under a folder (touches nothing). */
export async function proposeFolderSort(folder: string): Promise<SortProposalItem[]> {
  try {
    return await invoke<SortProposalItem[]>("propose_folder_sort", { folder });
  } catch {
    return [];
  }
}

/** "full" = built with local AI; "lite" = Clean + Sort build (no AI inside).
 *  Outside Tauri (browser preview) we report "full". */
export async function buildFlavor(): Promise<"full" | "lite"> {
  try {
    return (await invoke<string>("build_flavor")) === "lite" ? "lite" : "full";
  } catch {
    return "full";
  }
}

/** Rule-based sort proposal (no AI, any file type): files directly inside
 *  `folder`, grouped by type or by modified year-month. Touches nothing. */
export async function proposeRuleSort(folder: string, mode: "type" | "date"): Promise<SortProposalItem[]> {
  try {
    const items = await invoke<{ name: string; path: string; topic: string }[]>("propose_rule_sort", { folder, mode });
    return items.map((it) => ({ doc_id: 0, ...it }));
  } catch (e) {
    if (import.meta.env.DEV)
      return [
        { doc_id: 0, name: "report.pdf", path: `${folder}/report.pdf`, topic: mode === "type" ? "Tai lieu" : "2025-03" },
        { doc_id: 0, name: "IMG_0281.JPG", path: `${folder}/IMG_0281.JPG`, topic: mode === "type" ? "Hinh anh" : "2024-11" },
      ];
    throw e;
  }
}

export interface ApplySortReport {
  done: { from: string; to: string }[];
  /** Files refused (outside folder, unsafe name, missing, or move failed). */
  skipped: string[];
}

/** Apply a sort plan (moves real files, appends to the undo log). The
 *  destination `<folder>/<topic>/<name>` is computed by the backend. */
export async function applyFolderSort(folder: string, plan: { from: string; topic: string }[]): Promise<ApplySortReport> {
  return await invoke<ApplySortReport>("apply_folder_sort", { folder, plan });
}

/** Undo all logged sorts in a folder. `remaining` = entries kept for retry. */
export async function undoFolderSort(folder: string): Promise<{ restored: number; remaining: number }> {
  return await invoke<{ restored: number; remaining: number }>("undo_folder_sort", { folder });
}

/** Whether a folder has a pending sort to undo. */
export async function hasSortUndo(folder: string): Promise<boolean> {
  try {
    return await invoke<boolean>("has_sort_undo", { folder });
  } catch {
    return false;
  }
}

/** Reconcile a session's document references from its authoritative path list. */
export async function syncSessionRefs(sessionId: string, paths: string[]): Promise<void> {
  try {
    await invoke("sync_session_refs", { sessionId, paths });
  } catch {
    /* ignore */
  }
}

/** Number of docs in the active index built by an older pipeline (need re-index). */
export async function pipelineOutdated(): Promise<number> {
  try {
    return await invoke<number>("pipeline_outdated");
  } catch {
    return 0;
  }
}

export interface FactHit {
  value_text: string;
  value_num: number | null;
  currency: string | null;
  fact_type: string;
  doc_path: string;
  doc_name: string;
  page: number | null;
  snippet: string;
}

/** FACT query: amounts/dates/etc. extracted from evidence chunks, with citation.
 *  Works with Ollama OFF. */
export async function queryFacts(query: string, factType = "money"): Promise<FactHit[]> {
  try {
    return await invoke<FactHit[]>("query_facts", { query, factType });
  } catch {
    return [];
  }
}

export interface SummaryDocRef {
  doc_id: number;
  path: string;
  name: string;
}

/** Documents in the active index that still need a document-level summary. */
export async function docsNeedingSummary(): Promise<SummaryDocRef[]> {
  try {
    return await invoke<SummaryDocRef[]>("docs_needing_summary");
  } catch {
    return [];
  }
}

/** Store a document summary + embedding into the Summary Index. */
export async function saveDocSummary(docId: number, summary: string): Promise<void> {
  await invoke("save_doc_summary", { docId, summary });
}

/** Local AI step 2: "hồ sơ tài liệu" — what a file is + its key facts. */
export interface DocProfile {
  doc_type: string;
  title: string;
  summary: string;
  date: string | null;
  parties: string[];
  amounts: string[];
  ids: string[];
  deadlines: string[];
  keywords: string[];
}

export async function ollamaProfile(text: string, name: string, model: string): Promise<DocProfile> {
  return await invoke<DocProfile>("ollama_profile", { text, name, model });
}

export async function saveDocProfile(docId: number, profile: DocProfile): Promise<void> {
  await invoke("save_doc_profile", { docId, profile });
}

/** Stored profiles for these files (missing ones are simply left out). */
export async function docProfiles(paths: string[]): Promise<{ path: string; profile: DocProfile }[]> {
  if (!paths.length) return [];
  try {
    return await invoke<{ path: string; profile: DocProfile }[]>("doc_profiles", { paths });
  } catch {
    return [];
  }
}

export interface SummaryHit {
  path: string;
  name: string;
  summary: string;
}

/** Search the Summary Index for the most relevant document summaries. */
export async function summarySearch(query: string, k = 6): Promise<SummaryHit[]> {
  try {
    return await invoke<SummaryHit[]>("summary_search", { query, k });
  } catch {
    return [];
  }
}

/** Whether the `ollama` binary is installed (even if the server isn't running). */
export async function ollamaBinaryStatus(): Promise<boolean> {
  try {
    return await invoke<boolean>("ollama_binary_status");
  } catch {
    return false;
  }
}

/** Total physical RAM in GB (0 if unknown) — used to suggest a model size. */
export async function systemRamGb(): Promise<number> {
  try {
    return await invoke<number>("system_ram_gb");
  } catch {
    return 0;
  }
}

export interface Capability {
  ram_gb: number;
  cpu_cores: number;
  tier: number;
  class: "low" | "mid" | "high";
  ollama_running: boolean;
  ollama_installed: boolean;
  models: string[];
  ocr_ready: boolean;
  server_configured: boolean;
  suggested_model: string;
  can_ai: boolean;
  can_overview: boolean;
  can_topic_sort: boolean;
  can_graph: boolean;
}

/** Detect what this machine can do (RAM/CPU/Ollama/OCR/server → tier + flags). */
export async function capability(): Promise<Capability> {
  try {
    return await invoke<Capability>("capability");
  } catch {
    return {
      ram_gb: 0,
      cpu_cores: 1,
      tier: 0,
      class: "low",
      ollama_running: false,
      ollama_installed: false,
      models: [],
      ocr_ready: false,
      server_configured: false,
      suggested_model: "qwen3:4b",
      can_ai: false,
      can_overview: false,
      can_topic_sort: false,
      can_graph: false,
    };
  }
}

/** Pull an Ollama model. Long-running — subscribe with onOllamaPullProgress first. */
export async function ollamaPull(model: string): Promise<void> {
  await invoke("ollama_pull", { model });
}

export interface InstallProgress {
  stage: "downloading" | "extracting" | "installing" | "starting" | "done" | "error";
  completed_mb: number;
  total_mb: number;
  error: string | null;
}

/** First-time setup of the managed Ollama runtime (macOS): download, run headless.
 *  The user never sees or opens Ollama. Confirm before calling. */
export async function setupOllamaRuntime(): Promise<void> {
  await invoke("setup_ollama_runtime");
}

/** On later launches: start the managed runtime if it's set up but not running. */
export async function startOllamaRuntime(): Promise<boolean> {
  try {
    return await invoke<boolean>("start_ollama_runtime");
  } catch {
    return false;
  }
}

/** Current OS: "macos" | "windows" | "linux". For platform-specific UI. */
export async function osPlatform(): Promise<string> {
  try {
    return await invoke<string>("os_platform");
  } catch {
    return "macos";
  }
}

export async function onOllamaInstallProgress(cb: (p: InstallProgress) => void): Promise<UnlistenFn> {
  return await listen<InstallProgress>("ollama-install-progress", (e) => cb(e.payload));
}

export interface PullProgress {
  status: string;
  completed: number;
  total: number;
  done: boolean;
  error: string | null;
}

/** Subscribe to model-download progress events. Returns an unlisten function. */
export async function onOllamaPullProgress(cb: (p: PullProgress) => void): Promise<UnlistenFn> {
  return await listen<PullProgress>("ollama-pull-progress", (e) => cb(e.payload));
}

// ---- File browser --------------------------------------------------------

export interface BrowseEntry {
  path: string;
  name: string;
  is_dir: boolean;
  kind: SourceKind | null;
  size: number;
}

export interface DirListing {
  path: string;
  parent: string | null;
  entries: BrowseEntry[];
}

/** List folders + supported files in a directory. */
export async function listDir(path: string): Promise<DirListing> {
  try {
    return await invoke<DirListing>("list_dir", { path });
  } catch (e) {
    if (import.meta.env.DEV) return devListing(path);
    throw e;
  }
}

/** Common starting points (Home, Desktop, Documents, Downloads). */
export async function browseRoots(): Promise<BrowseEntry[]> {
  try {
    return await invoke<BrowseEntry[]>("browse_roots");
  } catch (e) {
    if (import.meta.env.DEV)
      return [
        { path: "/Users/mac", name: "Nhà", is_dir: true, kind: null, size: 0 },
        { path: "/Users/mac/Desktop", name: "Desktop", is_dir: true, kind: null, size: 0 },
        { path: "/Users/mac/Documents", name: "Documents", is_dir: true, kind: null, size: 0 },
      ];
    throw e;
  }
}

/** Classify dropped paths (files vs folders) with light metadata. */
export async function describeDropped(paths: string[]): Promise<BrowseEntry[]> {
  return await invoke<BrowseEntry[]>("describe_dropped", { paths });
}

// ---- Dọn dẹp (Cleaner) ---------------------------------------------------

export interface FileMeta {
  path: string;
  name: string;
  size: number;
  mtime?: number;
}

export interface ScanResult {
  files: FileMeta[];
  /** Folders with nothing inside (or only .DS_Store-style junk). */
  empty_dirs: string[];
  /** True when the scan hit its file cap — results are partial. */
  truncated: boolean;
  /** App-managed folders (Library, *.photoslibrary, *.app…) deliberately skipped. */
  skipped_protected: number;
}

/** Recursively scan a folder for files (metadata only, never follows symlinks). */
export async function scanFilesDeep(path: string): Promise<ScanResult> {
  try {
    return await invoke<ScanResult>("scan_files_deep", { path });
  } catch (e) {
    if (import.meta.env.DEV)
      return {
        files: [
          { path: `${path}/video-2024.mov`, name: "video-2024.mov", size: 1_540_000_000, mtime: 1_600_000_000 },
          { path: `${path}/backup.zip`, name: "backup.zip", size: 890_000_000 },
          { path: `${path}/dataset.csv`, name: "dataset.csv", size: 220_000_000 },
          { path: `${path}/photos/IMG_0281.JPG`, name: "IMG_0281.JPG", size: 2_100_000 },
          { path: `${path}/photos/IMG_0281 copy.JPG`, name: "IMG_0281 copy.JPG", size: 2_100_000 },
          { path: `${path}/photos/IMG_0281-edited.jpg`, name: "IMG_0281-edited.jpg", size: 1_300_000 },
          { path: `${path}/report.pdf`, name: "report.pdf", size: 350_000 },
          { path: `${path}/report (1).pdf`, name: "report (1).pdf", size: 350_000 },
          { path: `${path}/.DS_Store`, name: ".DS_Store", size: 6_148 },
        ],
        empty_dirs: [`${path}/old-empty`],
        truncated: false,
        skipped_protected: 1,
      };
    throw e;
  }
}

export interface DupeGroup {
  size: number;
  /** Byte-identical files; files[0] is the suggested copy to keep. */
  files: FileMeta[];
}

/** Byte-for-byte duplicate detection (runs entirely in Rust). */
export async function findDuplicates(files: FileMeta[]): Promise<{ groups: DupeGroup[]; checked: number }> {
  try {
    return await invoke<{ groups: DupeGroup[]; checked: number }>("find_duplicates", {
      files: files.map((f) => ({ path: f.path, name: f.name, size: f.size, mtime: f.mtime ?? 0 })),
    });
  } catch (e) {
    if (import.meta.env.DEV) {
      const m = new Map<string, FileMeta[]>();
      for (const f of files) {
        const k = `${f.size}-${f.name.replace(/ copy| \(1\)/g, "")}`;
        m.set(k, [...(m.get(k) ?? []), f]);
      }
      const groups = [...m.values()].filter((g) => g.length > 1).map((g) => ({ size: g[0].size, files: g }));
      return { groups, checked: groups.reduce((s, g) => s + g.files.length, 0) };
    }
    throw e;
  }
}

export interface SimilarImage extends FileMeta {
  width: number;
  height: number;
  /** Bits different from the group's best image (0 = the best image itself). */
  distance: number;
}

export interface SimilarReport {
  /** files[0] of each group = best quality (most pixels) — suggested keeper. */
  groups: { files: SimilarImage[] }[];
  /** Probably out of focus (nothing pre-selected). */
  blurry: SimilarImage[];
  /** Probably taken in the dark. */
  dark: SimilarImage[];
  scanned: number;
  failed: number;
  truncated: boolean;
}

/** Perceptual-hash search for images that look alike (no AI). Hashes are cached. */
export async function findSimilarImages(files: FileMeta[], threshold?: number): Promise<SimilarReport> {
  try {
    return await invoke<SimilarReport>("find_similar_images", {
      files: files.map((f) => ({ path: f.path, name: f.name, size: f.size, mtime: f.mtime ?? 0 })),
      threshold,
    });
  } catch (e) {
    if (import.meta.env.DEV) {
      const imgs = files.filter((f) => /\.(jpe?g|png|webp)$/i.test(f.name) && !/ copy/.test(f.name));
      const groups =
        imgs.length >= 2
          ? [{ files: imgs.slice(0, 2).map((f, i) => ({ ...f, mtime: f.mtime ?? 0, width: i ? 1600 : 4032, height: i ? 1200 : 3024, distance: i * 3 })) }]
          : [];
      return { groups, blurry: [], dark: [], scanned: imgs.length, failed: 0, truncated: false };
    }
    throw e;
  }
}

/** Folders where Zalo PC keeps received files: Windows “Zalo Received Files”,
 *  Mac ZaloData/media/<account>/ZaloDownloads (one per account). Biggest first. */
export interface ZaloFolder { path: string; size: number; label: string }
export async function zaloFolders(): Promise<ZaloFolder[]> {
  try {
    return await invoke<ZaloFolder[]>("zalo_folders");
  } catch {
    return import.meta.env.DEV
      ? [
          { path: "/Users/mac/Library/Application Support/ZaloData/media/1561721025701066290/ZaloDownloads", size: 51_500_000_000, label: "Zalo – tài khoản …6290" },
          { path: "/Users/mac/Library/Application Support/ZaloData/media/2131595643366256826/ZaloDownloads", size: 98_000_000, label: "Zalo – tài khoản …6826" },
        ]
      : [];
  }
}

export async function onSimilarProgress(cb: (p: { done: number; total: number }) => void): Promise<UnlistenFn> {
  try {
    return await listen<{ done: number; total: number }>("similar-progress", (e) => cb(e.payload));
  } catch {
    return () => {};
  }
}

// ---- Công cụ văn phòng ----------------------------------------------------

export interface ToolResult {
  /** Created files/folders. */
  outputs: string[];
  skipped: { path: string; reason: string }[];
  bytes_in: number;
  bytes_out: number;
  count: number;
}

export interface ShrinkResult {
  files: { input: string; output: string; before: number; after: number }[];
  skipped: { path: string; reason: string }[];
}

function devTool(outputs: string[], count = 2): ToolResult {
  return { outputs, skipped: [], bytes_in: 8_400_000, bytes_out: 5_100_000, count };
}

async function tool<T>(cmd: string, args: Record<string, unknown>, dev: () => T): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    if (import.meta.env.DEV && String(e).includes("invoke")) {
      await new Promise((r) => setTimeout(r, 600));
      return dev();
    }
    throw e;
  }
}

export const toolZip = (paths: string[], trashOriginals: boolean) =>
  tool<ToolResult>("tool_zip", { paths, trashOriginals }, () => devTool(["/Users/mac/Downloads/Ho so.zip"], 12));
export const toolExtract = (paths: string[]) =>
  tool<ToolResult>("tool_extract", { paths }, () => devTool(["/Users/mac/Downloads/Ho so (2)"], 12));
export const toolImagesToPdf = (paths: string[]) =>
  tool<ToolResult>("tool_images_to_pdf", { paths }, () => devTool(["/Users/mac/Downloads/2 anh.pdf"]));
export const toolPdfMerge = (paths: string[]) =>
  tool<ToolResult>("tool_pdf_merge", { paths }, () => devTool(["/Users/mac/Downloads/tai-lieu-1 (gop).pdf"], 7));
export const toolPdfExtract = (path: string, pages: string) =>
  tool<ToolResult>("tool_pdf_extract", { path, pages }, () => devTool(["/Users/mac/Downloads/tai-lieu (trang 1-3).pdf"], 3));
export const toolPdfSplit = (path: string) =>
  tool<ToolResult>("tool_pdf_split", { path }, () => devTool(["/Users/mac/Downloads/tai-lieu (tung trang)"], 5));
export const toolPdfRotate = (path: string, degrees: number, pages: string) =>
  tool<ToolResult>("tool_pdf_rotate", { path, degrees, pages }, () => devTool(["/Users/mac/Downloads/tai-lieu (xoay).pdf"], 5));
export const toolShrinkImages = (
  paths: string[],
  options: { max_side: number; quality: number; to_jpeg: boolean },
  replace: boolean,
) =>
  tool<ShrinkResult>("tool_shrink_images", { paths, options, replace }, () => ({
    files: paths.map((p) => ({ input: p, output: p.replace(/\.(\w+)$/, "-nho.jpg"), before: 4_200_000, after: 610_000 })),
    skipped: [],
  }));

export interface OfficeStatus {
  /** LibreOffice binary path, if installed. */
  soffice: string | null;
  /** Microsoft Office apps usable on Windows: "word" | "excel" | "powerpoint". */
  ms_office: string[];
  /** Ghostscript binary path, if installed. */
  gs: string | null;
}

export const officeStatus = () =>
  tool<OfficeStatus>("office_status", {}, () => ({ soffice: "/Applications/LibreOffice.app/Contents/MacOS/soffice", ms_office: [], gs: null }));
export const toolOfficeToPdf = (paths: string[]) =>
  tool<ToolResult>("tool_office_to_pdf", { paths }, () => devTool(paths.map((p) => p.replace(/\.\w+$/, ".pdf")), paths.length));
export const toolPdfCompress = (paths: string[], level: "strong" | "medium" | "light") =>
  tool<ToolResult & { method: string }>("tool_pdf_compress", { paths, level }, () => ({
    ...devTool(paths.map((p) => p.replace(/\.pdf$/i, " (nho).pdf")), paths.length),
    method: "basic",
  }));

/** Total / free bytes of the disk holding the home folder. */
export const diskUsage = () =>
  tool<{ total: number; free: number }>("disk_usage", {}, () => ({ total: 512e9, free: 347e9 }));

/** The user's Downloads folder (null if unknown). */
export async function downloadsFolder(): Promise<string | null> {
  try {
    const { downloadDir } = await import("@tauri-apps/api/path");
    return await downloadDir();
  } catch {
    return import.meta.env.DEV ? "/Users/mac/Downloads" : null;
  }
}

/** A well-known user folder by name (null if unknown). */
export async function knownFolder(place: "downloads" | "desktop" | "documents" | "pictures"): Promise<string | null> {
  try {
    const p = await import("@tauri-apps/api/path");
    return await (place === "downloads" ? p.downloadDir() : place === "desktop" ? p.desktopDir() : place === "documents" ? p.documentDir() : p.pictureDir());
  } catch {
    return import.meta.env.DEV ? `/Users/mac/${{ downloads: "Downloads", desktop: "Desktop", documents: "Documents", pictures: "Pictures" }[place]}` : null;
  }
}

export interface WatermarkOptions {
  text: string;
  opacity?: number;
  color?: "gray" | "red" | "blue";
}
export type TargetResult = ToolResult & { reached: boolean };

/** Diagonal repeated text over images / PDF pages ("Chỉ dùng để nộp hồ sơ tại …"). */
export const toolWatermark = (paths: string[], options: WatermarkOptions) =>
  tool<ToolResult>("tool_watermark", { paths, options }, () =>
    devTool(paths.map((p) => p.replace(/\.(\w+)$/, " (dong dau).$1")), paths.length));
/** Compress PDFs / images to fit under `targetBytes`. */
export const toolCompressTarget = (paths: string[], targetBytes: number) =>
  tool<TargetResult>("tool_compress_target", { paths, targetBytes }, () => ({
    ...devTool(paths.map((p) => p.replace(/\.(\w+)$/, " (duoi 2 MB).$1")), paths.length),
    reached: true,
  }));
/** Photos of papers + PDFs → one dossier PDF (clean-up, watermark, size cap). */
export const toolDossier = (
  paths: string[],
  options: { enhance: boolean; grayscale: boolean; watermark?: WatermarkOptions | null; target_bytes?: number | null; name?: string },
) =>
  tool<TargetResult>("tool_dossier", { paths, options }, () => ({
    ...devTool(["/Users/mac/Downloads/" + (options.name || "Ho so") + ".pdf"], paths.length),
    bytes_out: 1_400_000,
    reached: true,
  }));

// ---- Chuyển file qua Wi-Fi ---------------------------------------------------

export interface TransferInfo {
  url: string;
  /** Ready-to-inline SVG of the QR code. */
  qr_svg: string;
  dest: string;
  shared: string[];
  /** Other LAN addresses of this computer to try if the phone cannot open the first one. */
  alternates: { url: string; qr_svg: string; label: string }[];
}
export type TransferEvent =
  | { kind: "received"; name: string; path: string; size: number }
  | { kind: "sent"; name: string }
  | { kind: "stopped"; reason: string };

const DEV_QR = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 21 21" width="240" height="240"><rect width="21" height="21" fill="#fff"/><path d="M1 1h7v7H1zM13 1h7v7h-7zM1 13h7v7H1zM10 10h2v2h-2zM14 14h3v3h-3z" fill="#000"/></svg>';
export const transferStart = (share: string[], dest?: string) =>
  tool<TransferInfo>("transfer_start", { share, dest: dest ?? null }, () => ({
    url: "http://192.168.1.20:51234/0f3a9c2e7b1d44a8a1c2d3e4f5a6b7c8/",
    qr_svg: DEV_QR,
    dest: "/Users/mac/Downloads/BIZZTALK",
    shared: share,
    alternates: [{ url: "http://10.0.0.7:51234/0f3a9c2e7b1d44a8a1c2d3e4f5a6b7c8/", qr_svg: DEV_QR, label: "Ethernet" }],
  }));
/** Windows: allow the app through the firewall for local-network devices (UAC prompt). */
export const transferAllowFirewall = () => tool<void>("transfer_allow_firewall", {}, () => undefined);
export const transferStop = () => tool<void>("transfer_stop", {}, () => undefined);
export const transferCurrent = () => tool<TransferInfo | null>("transfer_current", {}, () => null);
export async function onTransferEvent(cb: (e: TransferEvent) => void): Promise<UnlistenFn> {
  try {
    return await listen<TransferEvent>("transfer-event", (e) => cb(e.payload));
  } catch {
    return () => {};
  }
}

// ---- Két sắt -----------------------------------------------------------------

export interface VaultStatus { dir: string; exists: boolean; unlocked: boolean }
export interface VaultEntry { id: string; name: string; size: number; mtime: number; added: number }
export interface SensitiveFile { path: string; name: string; size: number; kind: string; /** Why it was flagged (never the full ID number). */ why?: string }

let devVault: VaultEntry[] = [];
let devUnlocked = false;
export const vaultStatus = () =>
  tool<VaultStatus>("vault_status", {}, () => ({ dir: "/Users/mac/Documents/BIZZTALK Ket sat", exists: devVault.length > 0 || devUnlocked, unlocked: devUnlocked }));
export const vaultCreate = (password: string) =>
  tool<void>("vault_create", { password }, () => { devUnlocked = true; });
export const vaultUnlock = (password: string) =>
  tool<void>("vault_unlock", { password }, () => { devUnlocked = true; });
export const vaultLock = () => tool<void>("vault_lock", {}, () => { devUnlocked = false; });
export const vaultList = () => tool<VaultEntry[]>("vault_list", {}, () => devVault);
export const vaultAdd = (paths: string[], trashOriginals: boolean) =>
  tool<{ verified: string[]; skipped: { path: string; reason: string }[] }>("vault_add", { paths, trashOriginals }, () => {
    devVault = [...devVault, ...paths.map((p, i) => ({ id: "ab" + i + Date.now(), name: p.split("/").pop() ?? p, size: 240_000, mtime: 0, added: Date.now() / 1000 }))];
    return { verified: paths, skipped: [] };
  });
export const vaultExtract = (ids: string[], dest: string) =>
  tool<string[]>("vault_extract", { ids, dest }, () => ids.map((id) => `${dest}/${id}.jpg`));
export const vaultDelete = (ids: string[]) =>
  tool<number>("vault_delete", { ids }, () => { devVault = devVault.filter((e) => !ids.includes(e.id)); return ids.length; });
export const findSensitiveFiles = () =>
  tool<SensitiveFile[]>("find_sensitive_files", {}, () => [
    { path: "/Users/mac/Downloads/CCCD_mat_truoc.jpg", name: "CCCD_mat_truoc.jpg", size: 1_200_000, kind: "Căn cước" },
    { path: "/Users/mac/Desktop/Sao ke VCB thang 10.pdf", name: "Sao ke VCB thang 10.pdf", size: 340_000, kind: "Sao kê ngân hàng" },
  ]);
/** Deeper scan by CONTENT (text of PDF/Word, OCR of photos when `ocr`). */
export const findSensitiveContent = (ocr: boolean, skip: string[]) =>
  tool<{ files: SensitiveFile[]; complete: boolean }>("find_sensitive_content", { ocr, skip }, () => ({
    files: [{ path: "/Users/mac/Documents/Scan_0012.jpg", name: "Scan_0012.jpg", size: 900_000, kind: "Căn cước", why: "Có chữ “can cuoc cong dan” và số giấy tờ (12 chữ số, đuôi …234)" }],
    complete: true,
  }));

/** E-invoices → organised copies + Excel. Mapped onto ToolResult for the Tools UI. */
export async function toolInvoices(paths: string[], model = ""): Promise<ToolResult & { duplicates: number; total_text: string; from_text: number }> {
  const r = await tool<{
    count: number; duplicates: number; total: number; total_text: string; from_text: number;
    out_dir: string; excel: string; skipped: { path: string; reason: string }[];
  }>("tool_invoices", { paths, model: model || null }, () => ({
    count: 12, duplicates: 1, total: 48_350_000, total_text: "48.350.000", from_text: 3,
    out_dir: "/Users/mac/Downloads/Hoa don (da sap xep)", excel: "/Users/mac/Downloads/Hoa don (da sap xep)/Tong hop hoa don.xlsx", skipped: [],
  }));
  return { outputs: [r.excel, r.out_dir], skipped: r.skipped, bytes_in: 0, bytes_out: 0, count: r.count, duplicates: r.duplicates, total_text: r.total_text, from_text: r.from_text };
}

/** Quick file search (names, whole home folder; the index builds in the background). */
export interface FileHit { path: string; name: string; size: number; mtime: number; dir: boolean }
export const quickSearchFiles = (q: string) =>
  tool<{ hits: FileHit[]; indexing: boolean; indexed: number }>("quick_search", { q }, () => {
    const all: FileHit[] = [
      { path: "/Users/mac/Documents/Hợp đồng/Hợp đồng thuê nhà 2025.pdf", name: "Hợp đồng thuê nhà 2025.pdf", size: 820_000, mtime: 1_760_000_000, dir: false },
      { path: "/Users/mac/Documents/Hợp đồng", name: "Hợp đồng", size: 0, mtime: 1_750_000_000, dir: true },
      { path: "/Users/mac/Downloads/hop_dong_mua_xe.docx", name: "hop_dong_mua_xe.docx", size: 54_000, mtime: 1_700_000_000, dir: false },
    ];
    const f = (s: string) => s.toLowerCase().normalize("NFD").replace(/[\u0300-\u036f]/g, "").replace(/đ/g, "d").replace(/[_.-]/g, " ");
    const w = f(q).split(/\s+/).filter(Boolean);
    return { hits: w.length ? all.filter((h) => w.every((x) => f(h.name).includes(x))) : [], indexing: false, indexed: 48_213 };
  });
/** Turn the system-wide ⌘⇧Space / Ctrl+Shift+Space shortcut on or off. */
export const setSearchShortcut = (enabled: boolean) => tool<boolean>("set_search_shortcut", { enabled }, () => enabled);
/** Programs and scripts BIZZTALK never launches (the capability denies them too):
 * a file that only looks like a document must not run. They are shown in their folder instead. */
export const RUNNABLE = /\.(app|exe|com|command|sh|bash|zsh|csh|bat|cmd|ps1|psm1|vbs|vbe|js|jse|wsf|wsh|msi|msp|pkg|mpkg|dmg|jar|lnk|scr|pif|cpl|hta|reg|workflow|scpt|applescript|terminal|url|webloc|inf|dll|so|dylib|run|appimage|deb|rpm)$/i;
/** Open a file with its default app (programs/scripts: show in folder instead). */
export async function openFilePath(path: string): Promise<void> {
  if (RUNNABLE.test(path.replace(/[\\/]+$/, ""))) {
    await revealItemInDir(path);
    return;
  }
  const { openPath } = await import("@tauri-apps/plugin-opener");
  await openPath(path);
}
export async function onQuickSearchShortcut(cb: () => void): Promise<UnlistenFn> {
  try {
    return await listen("quick-search", () => cb());
  } catch {
    return () => {};
  }
}

/** Full: offline voice input (whisper.cpp). */
export interface VoiceStatus { available: boolean; model_ready: boolean; model_path: string; download_mb: number }
export const voiceStatus = () =>
  tool<VoiceStatus>("voice_status", {}, () => ({ available: true, model_ready: false, model_path: "", download_mb: 190 }));
export const voiceDownload = () => tool<void>("voice_download", {}, () => undefined);
export const voiceTranscribe = (pcm: string) => tool<string>("voice_transcribe", { pcm }, () => "nén pdf dưới 2 MB");
export async function onVoiceProgress(cb: (p: { done: number; total: number }) => void): Promise<UnlistenFn> {
  try {
    return await listen<{ done: number; total: number }>("voice-progress", (e) => cb(e.payload));
  } catch {
    return () => {};
  }
}

export async function onToolProgress(cb: (p: { done: number; total: number }) => void): Promise<UnlistenFn> {
  try {
    return await listen<{ done: number; total: number }>("tool-progress", (e) => cb(e.payload));
  } catch {
    return () => {};
  }
}

/** Run an automatic sort rule now (files ≥ minAgeSecs old, never partial downloads). */
export async function autoSortFolder(folder: string, mode: "type" | "date", minAgeSecs: number): Promise<ApplySortReport> {
  return await invoke<ApplySortReport>("auto_sort_folder", { folder, mode, minAgeSecs });
}

/** Move files to the OS Trash (recoverable). Returns how many were moved. */
export interface TrashResult {
  moved: string[];
  failed: { path: string; error: string }[];
}

export async function moveToTrash(paths: string[]): Promise<TrashResult> {
  return await invoke<TrashResult>("move_to_trash", { paths });
}

/** Whole-machine file search via macOS Spotlight (mdfind). */
export async function spotlightSearch(query: string): Promise<FileMeta[]> {
  try {
    return await invoke<FileMeta[]>("spotlight_search", { query });
  } catch (e) {
    if (import.meta.env.DEV)
      return [
        { path: "/Users/mac/Documents/Kyoto University admission.pdf", name: "Kyoto University admission.pdf", size: 240000 },
        { path: "/Users/mac/Desktop/kyoto-trip-notes.md", name: "kyoto-trip-notes.md", size: 4200 },
        { path: "/Users/mac/Downloads/scholarship_kyoto.docx", name: "scholarship_kyoto.docx", size: 88000 },
      ];
    throw e;
  }
}

export interface MachineSource {
  path: string;
  name: string;
  locator: string;
  text: string;
}
export interface MachineAnswer {
  answer: string;
  sources: MachineSource[];
}

/** Whole-machine AI Q&A: Spotlight finds files → AI reads them → grounded answer. */
export async function machineAnswer(query: string, model: string): Promise<MachineAnswer> {
  try {
    return await invoke<MachineAnswer>("machine_answer", { query, model });
  } catch (e) {
    if (import.meta.env.DEV)
      return {
        answer:
          "Bạn có hồ sơ nhập học Đại học Kyoto (hạn nộp tháng 1) và một suất học bổng liên quan [Kyoto University admission.pdf · Trang 1]. Ghi chú chuyến đi cũng nhắc lịch thăm trường [kyoto-trip-notes.md · Dòng 3].",
        sources: [
          { path: "/Users/mac/Documents/Kyoto University admission.pdf", name: "Kyoto University admission.pdf", locator: "Trang 1", text: "Kyoto University graduate admission..." },
          { path: "/Users/mac/Desktop/kyoto-trip-notes.md", name: "kyoto-trip-notes.md", locator: "Dòng 3", text: "Thăm trường ngày 12..." },
        ],
      };
    throw e;
  }
}

// ---- LLM (Ollama) --------------------------------------------------------

export interface OllamaStatus {
  running: boolean;
  models: string[];
}

/** Check Ollama status + list downloaded models. */
/** Full: let the local AI turn a free-form request into one app action (raw JSON; validate with intentFromAi). */
export const aiParseCommand = (text: string, model: string) =>
  tool<Record<string, unknown>>("ai_parse_command", { text, model }, () => ({ action: "pdf_compress", size_mb: 2, text: null, place: null, view: null }));

export async function ollamaStatus(): Promise<OllamaStatus> {
  try {
    return await invoke<OllamaStatus>("ollama_status");
  } catch (e) {
    if (import.meta.env.DEV)
      return { running: true, models: ["qwen3:4b", "qwen2.5:3b", "llama3.2:3b"] };
    throw e;
  }
}

export interface ContextItem {
  text: string;
  source: string;
}

/** Grounded answer over provided context chunks via Ollama. */
export async function ollamaAnswer(
  query: string,
  model: string,
  contexts: ContextItem[],
  history?: string,
): Promise<string> {
  return await invoke<string>("ollama_answer", { query, model, contexts, history: history ?? null });
}

/** Expand a question into a few search queries (incl. English) for recall. */
export async function ollamaRewrite(query: string, model: string): Promise<string[]> {
  return await invoke<string[]>("ollama_rewrite", { query, model });
}

/** Summarize document text (grounded, Vietnamese) via Ollama. */
export async function ollamaSummarize(text: string, model: string): Promise<string> {
  return await invoke<string>("ollama_summarize", { text, model });
}

/** "Tóm tắt / nói về gì" over whole documents (or part summaries of long ones). */
export async function ollamaSummarizeRequest(query: string, model: string, contexts: ContextItem[], history?: string): Promise<string> {
  return await invoke<string>("ollama_summarize_request", { query, model, contexts, history: history ?? null });
}

/** Suggest starter questions from the user's file names. */
export async function ollamaSuggest(context: string, model: string): Promise<string[]> {
  return await invoke<string[]>("ollama_suggest", { context, model });
}

/** T6: compare 2–4 documents (grounded) → common points + differences. */
export async function compareFiles(paths: string[], model: string): Promise<string> {
  return await invoke<string>("compare_files", { paths, model });
}

/** C3 media-enrichment status: [providerId, label, available]. */
export async function ocrStatus(): Promise<[string, string, boolean]> {
  try {
    return await invoke<[string, string, boolean]>("ocr_status");
  } catch {
    return ["tesseract", "Tesseract OCR (vie+eng)", false];
  }
}

/** T8/C3: whether audio/video transcription is available (Phase 1: false). */
export async function avStatus(): Promise<boolean> {
  try {
    return await invoke<boolean>("av_status");
  } catch {
    return false;
  }
}

// DEV-only preview data (never used inside a real Tauri window, where the
// commands above succeed). Lets the browser UI be exercised in a plain browser.
function devListing(path: string): DirListing {
  const mk = (name: string, is_dir: boolean, kind: SourceKind | null = null, size = 0): BrowseEntry => ({
    path: `${path}/${name}`,
    name,
    is_dir,
    kind,
    size,
  });
  const entries: BrowseEntry[] =
    path === "/Users/mac/Desktop"
      ? [
          mk("Hồ sơ nhà", true),
          mk("Nghiên cứu", true),
          mk("business-model.pdf", false, "document", 359_000),
          mk("ghi-chu.md", false, "document", 4_200),
          mk("hoa-don.jpg", false, "image", 1_500_000),
        ]
      : [
          mk("Desktop", true),
          mk("Documents", true),
          mk("Downloads", true),
          mk("bao-cao-quy-3.xlsx", false, "document", 53_000),
        ];
  return { path, parent: path === "/Users/mac" ? "/Users" : "/Users/mac", entries };
}

// ---- Local AI step 3: office work -----------------------------------------

/** One clause-level difference between two versions ("them" / "bo" / "sua"). */
export interface Change {
  kind: "them" | "bo" | "sua";
  clause: string;
  old: string;
  new: string;
}

export interface ExtractedTable {
  title: string;
  rows: string[][];
  dropped: number;
}

export async function workDiff(oldText: string, newText: string): Promise<Change[]> {
  return await invoke<Change[]>("work_diff", { oldText, newText });
}

export async function workExplainChanges(changes: Change[], oldName: string, newName: string, model: string): Promise<string> {
  return await invoke<string>("work_explain_changes", { changes, oldName, newName, model });
}

export async function workExtractTable(text: string, request: string, model: string): Promise<ExtractedTable> {
  return await invoke<ExtractedTable>("work_extract_table", { text, request, model });
}

export async function workDraft(kind: string, notes: string, context: string, model: string): Promise<string> {
  return await invoke<string>("work_draft", { kind, notes, context, model });
}

/** Save to Documents/BIZZTALK; returns the saved file's path. */
export async function workExportDocx(name: string, text: string): Promise<string> {
  return await invoke<string>("work_export_docx", { name, text });
}

export async function workExportXlsx(name: string, rows: string[][]): Promise<string> {
  return await invoke<string>("work_export_xlsx", { name, rows });
}

// ---- Local AI step 4: recordings + study pack ------------------------------

export const audioRecStart = (name: string) => tool<string>("audio_rec_start", { name }, () => `/Users/mac/Documents/BIZZTALK/Ghi âm/${name}.wav`);
export const audioRecAppend = (pcm: string) => tool<number>("audio_rec_append", { pcm }, () => 0);
export const audioRecStop = () => tool<{ path: string; seconds: number }>("audio_rec_stop", {}, () => ({ path: "/Users/mac/Documents/BIZZTALK/Ghi âm/Bai giang.wav", seconds: 12 }));
export interface TranscriptResult { path: string; text: string; seconds: number; cancelled: boolean }
export async function audioTranscribe(path: string): Promise<TranscriptResult> {
  return await invoke<TranscriptResult>("audio_transcribe", { path });
}
export async function audioTranscribeCancel(): Promise<void> {
  await invoke("audio_transcribe_cancel").catch(() => {});
}
export async function onTranscribeProgress(cb: (p: { done: number; total: number }) => void): Promise<UnlistenFn> {
  try {
    return await listen<{ done: number; total: number }>("transcribe-progress", (e) => cb(e.payload));
  } catch {
    return () => {};
  }
}

export interface Card { front: string; back: string; source: string }
export interface QuizQ { question: string; options: string[]; answer: number; explain: string; source: string }

export async function studyOutline(text: string, title: string, model: string): Promise<string> {
  return await invoke<string>("study_outline", { text, title, model });
}
export async function studyCards(text: string, n: number, model: string): Promise<Card[]> {
  return await invoke<Card[]>("study_cards", { text, n, model });
}
export async function studyQuiz(text: string, n: number, model: string): Promise<QuizQ[]> {
  return await invoke<QuizQ[]>("study_quiz", { text, n, model });
}

// ---- Local AI step 5: research pack ----
export interface PaperMeta {
  title: string;
  authors: string[];
  year: string;
  journal: string;
  volume: string;
  issue: string;
  pages: string;
  publisher: string;
  place: string;
  doi: string;
  url: string;
  kind: string;
  lang: string;
}
export interface SummaryPart { text: string; source: string }
export interface PaperSummary {
  problem: SummaryPart;
  objective: SummaryPart;
  method: SummaryPart;
  data: SummaryPart;
  findings: SummaryPart;
  limits: SummaryPart;
  contribution: SummaryPart;
  dropped: number;
}
export async function researchMeta(path: string, text: string): Promise<PaperMeta> {
  return await invoke<PaperMeta>("research_meta", { path, text });
}
export async function researchMetaAi(text: string, model: string): Promise<PaperMeta> {
  return await invoke<PaperMeta>("research_meta_ai", { text, model });
}
export async function researchSummary(text: string, title: string, model: string): Promise<PaperSummary> {
  return await invoke<PaperSummary>("research_summary", { text, title, model });
}

// ---- Local AI step 6 ----
/** Read an image / scanned PDF with a vision model (blocks like extractText). */
export async function visionRead(path: string, model: string): Promise<TextBlock[]> {
  return await invoke<TextBlock[]>("vision_read", { path, model });
}

export interface CloudPublic { configured: boolean; base_url: string; host: string; model: string }
export const cloudConfigGet = () => tool<CloudPublic>("cloud_config_get", {}, () => ({ configured: false, base_url: "", host: "", model: "" }));
export async function cloudConfigSet(baseUrl: string, model: string, key: string): Promise<CloudPublic> {
  return await invoke<CloudPublic>("cloud_config_set", { baseUrl, model, key });
}
export async function cloudConfigClear(): Promise<void> {
  await invoke("cloud_config_clear");
}
export async function cloudAnswer(query: string, contexts: { text: string; source: string }[], history: string, summarize: boolean): Promise<string> {
  return await invoke<string>("cloud_answer", { query, contexts, history, summarize });
}

// ---- Default app: "Mở bằng BIZZTALK", always ready (tray + start with computer) ----

/** Files opened with BIZZTALK from Finder / File Explorer that are waiting to be handled. */
export async function takeOpenedFiles(): Promise<string[]> {
  try {
    return await invoke<string[]>("take_opened_files");
  } catch {
    return [];
  }
}

/** Called when files are opened with BIZZTALK while it is already running. */
export async function onOpenFiles(cb: () => void): Promise<UnlistenFn> {
  try {
    return await listen("open-files", () => cb());
  } catch {
    return () => {};
  }
}

/** The vault locked by itself ("idle" after 5 minutes, "hidden" when the window went to the tray). */
export async function onVaultLocked(cb: (why: string) => void): Promise<UnlistenFn> {
  try {
    return await listen<string>("vault-locked", (e) => cb(e.payload));
  } catch {
    return () => {};
  }
}

export async function alwaysReadyGet(): Promise<boolean> {
  try {
    return await invoke<boolean>("always_ready_get");
  } catch {
    return false;
  }
}

/** Start with the computer (hidden in the tray) and hide instead of quitting. */
export async function alwaysReadySet(on: boolean): Promise<boolean> {
  return await invoke<boolean>("always_ready_set", { on });
}

// ---- Backup & restore (backup.rs) ----

export interface BackupInfo {
  path: string;
  files: number;
  size: number;
  with_index: boolean;
}
export interface BackupManifest {
  app: string;
  version: string;
  created: string;
  with_index: boolean;
  files: string[];
}

/** Save the app's data into one .zip (default folder: Documents). */
export async function backupCreate(withIndex: boolean, destDir?: string, password?: string): Promise<BackupInfo> {
  return await invoke<BackupInfo>("backup_create", { destDir: destDir ?? null, withIndex, password: password || null });
}
/** Error text of a locked backup asked for without (the right) password. */
export const BACKUP_NEEDS_PASSWORD = "CAN_MAT_KHAU";
export async function backupInspect(path: string, password?: string): Promise<BackupManifest> {
  return await invoke<BackupManifest>("backup_inspect", { path, password: password || null });
}
/** Restore a backup (the current data is saved first inside the app's folder). */
export async function backupRestore(path: string, password?: string): Promise<string[]> {
  return await invoke<string[]>("backup_restore", { path, password: password || null });
}

// ---- In-app update (update.rs) -------------------------------------------
export interface UpdateInfo { version: string; notes: string | null; date: string | null }
/** True when this build has the update key + releases repository built in. */
export const updateSupported = () => tool<boolean>("update_supported", {}, () => false);
export const updateCheck = () => invoke<UpdateInfo | null>("update_check");
export const updateInstall = () => invoke<void>("update_install");
export const updateRestart = () => invoke<void>("update_restart");
export async function onUpdateProgress(cb: (p: { done: number; total: number | null }) => void): Promise<UnlistenFn> {
  return await listen<{ done: number; total: number | null }>("update-progress", (e) => cb(e.payload));
}

/** Write the papers calendar (.ics); no `dest` = temporary copy to share with the phone. */
export const papersIcs = (content: string, dest?: string) => tool<string>("papers_ics", { content, dest: dest ?? null }, () => "/tmp/Lich-giay-to-BIZZTALK.ics");
export async function pickSavePath(defaultPath: string, filters: { name: string; extensions: string[] }[]): Promise<string | null> {
  const { save } = await import("@tauri-apps/plugin-dialog");
  return (await save({ defaultPath, filters })) ?? null;
}
