import { extractText, type Extraction } from "../bridge";

/**
 * Runtime cache of extraction results, keyed by file path. Extraction is done
 * once per file per app run; results are not persisted (T3 handles the durable
 * index). Keeps re-selecting a source instant.
 */
const cache = new Map<string, Extraction>();

export async function getExtraction(path: string): Promise<Extraction> {
  const hit = cache.get(path);
  if (hit) return hit;
  const ex = await extractText(path);
  cache.set(path, ex);
  return ex;
}

export function invalidateExtraction(path: string): void {
  cache.delete(path);
}

// DEV-only: lets the preview be exercised with seeded extractions without a
// Tauri backend. Stripped from production builds (import.meta.env.DEV).
if (import.meta.env.DEV && typeof window !== "undefined") {
  (window as unknown as { __pdlSeedExtraction?: unknown }).__pdlSeedExtraction = (
    ex: Extraction,
  ) => cache.set(ex.path, ex);
}
